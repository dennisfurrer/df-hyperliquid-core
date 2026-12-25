//! gRPC for native programs (features `native` and `grpc`): a [`Stream`] opens TCP and TLS to a
//! [`Call`]'s host, drives a [`Conn`] over it and hands back the call's messages one at a time.
//! TLS is rustls with the webpki roots and offers no ALPN; the client starts with the HTTP/2
//! preface, which Dwellir's server takes. One call per connection.
//!
//! ```no_run
//! use df_hyperliquid_core::client::native::grpc::Stream;
//! use df_hyperliquid_core::grpc::{Call, L2BookRequest, L2BookUpdate};
//!
//! # async fn run() -> Result<(), df_hyperliquid_core::grpc::GrpcError> {
//! let key = std::env::var("DWELLIR_API_KEY").unwrap_or_default();
//! let mut stream = Stream::open(&Call::l2_book(&key, &L2BookRequest::new("BTC"))).await?;
//! while let Some(update) = stream.next_as::<L2BookUpdate>().await? {
//!     println!("{} at block {}: {:?}", update.book.coin, update.block_number, update.book.touch());
//! }
//! # Ok(())
//! # }
//! ```

use std::collections::VecDeque;
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::{self, RootCertStore, pki_types::ServerName};

use crate::client::native::TIMEOUT;
use crate::grpc::{Call, Conn, Event, GrpcError, Message};

/// How much is read from the socket at a time.
const READ_SIZE: usize = 64 << 10;

/// One call on its own TLS connection. Dropping it closes the connection, which cancels the call.
pub struct Stream {
    tls: TlsStream<TcpStream>,
    conn: Conn,
    /// Bytes taken from the [`Conn`] and not yet written.
    out: Vec<u8>,
    /// Whether bytes given to TLS may not have reached the socket.
    unflushed: bool,
    events: VecDeque<Event>,
    buf: Vec<u8>,
    done: bool,
}

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stream").field("queued", &self.events.len()).field("done", &self.done).finish_non_exhaustive()
    }
}

impl Stream {
    /// Connects to the call's host and port, completes the TLS handshake and sends the call.
    /// Must be awaited inside a tokio runtime.
    pub async fn open(call: &Call) -> Result<Stream, GrpcError> {
        let name = ServerName::try_from(call.host().to_owned())
            .map_err(|error| GrpcError::Connection(format!("host {}: {error}", call.host())))?;
        let connector = TlsConnector::from(tls_config()?);
        let opening = async {
            let tcp = TcpStream::connect((call.host(), call.port())).await.map_err(failed("connect"))?;
            tcp.set_nodelay(true).map_err(failed("connect"))?;
            let tls = connector.connect(name, tcp).await.map_err(failed("TLS"))?;
            let mut stream = Stream {
                tls,
                conn: Conn::new(call),
                out: Vec::new(),
                unflushed: false,
                events: VecDeque::new(),
                buf: vec![0; READ_SIZE],
                done: false,
            };
            stream.write_out().await?;
            Ok(stream)
        };
        tokio::time::timeout(TIMEOUT, opening)
            .await
            .unwrap_or_else(|_| Err(GrpcError::Connection("connect: no answer in time".to_owned())))
    }

    /// Writes what the [`Conn`] has to send and flushes it. Dropped part way, the next call carries on.
    async fn write_out(&mut self) -> Result<(), GrpcError> {
        loop {
            if self.conn.has_output() {
                self.out.extend_from_slice(&self.conn.output());
            }
            if !self.out.is_empty() {
                self.unflushed = true;
                let written = self.tls.write(&self.out).await.map_err(|error| self.fail("write", &error))?;
                if written == 0 {
                    return Err(self.closed());
                }
                self.out.drain(..written.min(self.out.len()));
                continue;
            }
            if self.unflushed {
                self.tls.flush().await.map_err(|error| self.fail("write", &error))?;
                self.unflushed = false;
            }
            return Ok(());
        }
    }

    /// The next message's protobuf bytes. `Ok(None)` once the call has ended cleanly; an `Err`
    /// says why it ended otherwise, once, and every call after the end gives `Ok(None)`.
    ///
    /// Cancel safe: a `next` dropped before it finishes, as in a `tokio::select!` with a timer,
    /// loses nothing, and the next call carries on. Pings and window updates are answered while
    /// `next` is awaited, so a program reads the stream without long pauses.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, GrpcError> {
        loop {
            match self.events.pop_front() {
                Some(Event::Message(message)) => return Ok(Some(message)),
                Some(Event::End(result)) => {
                    self.done = true;
                    return result.map(|()| None);
                }
                None => {}
            }
            if self.done {
                return Ok(None);
            }
            self.write_out().await?;
            let read = self.tls.read(&mut self.buf).await.map_err(|error| self.fail("read", &error))?;
            let Some(bytes) = self.buf.get(..read).filter(|bytes| !bytes.is_empty()) else {
                return Err(self.closed());
            };
            let events = self.conn.feed(bytes);
            self.events.extend(events);
        }
    }

    /// The next message read as `T`, such as [`crate::grpc::L2BookUpdate`]; as [`Stream::next`]
    /// otherwise. A message that does not read is [`GrpcError::BadMessage`], and the call goes on.
    pub async fn next_as<T: Message>(&mut self) -> Result<Option<T>, GrpcError> {
        match self.next().await? {
            Some(message) => Ok(Some(T::decode(&message)?)),
            None => Ok(None),
        }
    }

    /// Whether the call has ended.
    #[must_use]
    pub const fn is_done(&self) -> bool {
        self.done
    }

    fn fail(&mut self, doing: &str, error: &std::io::Error) -> GrpcError {
        self.done = true;
        GrpcError::Connection(format!("{doing}: {error}"))
    }

    fn closed(&mut self) -> GrpcError {
        self.done = true;
        GrpcError::Connection("the server closed the connection".to_owned())
    }
}

/// rustls with ring and the webpki roots, offering no ALPN protocol.
fn tls_config() -> Result<Arc<rustls::ClientConfig>, GrpcError> {
    let roots: RootCertStore = webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect();
    // rustls 0.23.49 deprecates ring for its lack of post-quantum key exchange. The other provider
    // needs a C toolchain, and reqwest and tokio-tungstenite use ring here too.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|error| GrpcError::Connection(format!("TLS: {error}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

fn failed(doing: &'static str) -> impl Fn(std::io::Error) -> GrpcError {
    move |error| GrpcError::Connection(format!("{doing}: {error}"))
}

#[cfg(test)]
#[path = "tests/grpc.rs"]
mod tests;
