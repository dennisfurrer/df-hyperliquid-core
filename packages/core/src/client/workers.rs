//! gRPC in a Cloudflare Worker (feature `workers`): a [`Stream`] opens a TLS socket with
//! `connect()` from the runtime's `cloudflare:sockets` module, drives a [`Conn`] over it and hands
//! back the call's messages one at a time. A Worker's socket cannot offer ALPN; the client starts
//! with the HTTP/2 preface, which Dwellir's server takes. Nothing here reads the clock, which a
//! Worker does not have for Rust's `std::time`; opening is timed with the runtime's `setTimeout`. One
//! call per socket.
//!
//! Only a Worker has `cloudflare:sockets`: a wasm module built with this feature fails to load
//! anywhere else, so a browser build leaves the feature off.
//!
//! ```ignore
//! use df_hyperliquid_core::client::workers::Stream;
//! use df_hyperliquid_core::grpc::{Call, L2BookRequest, L2BookUpdate};
//!
//! let mut stream = Stream::open(&Call::l2_book(&key, &L2BookRequest::new("BTC"))).await?;
//! let stop = stream.stopper(); // stop.stop() from another task ends the call
//! while let Some(update) = stream.next_as::<L2BookUpdate>().await? {
//!     // update.book, update.block_number
//! }
//! ```

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Poll, Waker};

use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{ReadableStream, ReadableStreamDefaultReader, WritableStream, WritableStreamDefaultWriter};

use crate::grpc::{Call, Conn, Event, GrpcError, Message};

#[wasm_bindgen(module = "cloudflare:sockets")]
extern "C" {
    /// `connect(address, options)`: a TCP socket, TLS when `secureTransport` is `"on"`.
    #[wasm_bindgen(catch, js_name = connect)]
    fn connect(address: &JsValue, options: &JsValue) -> Result<Socket, JsValue>;
}

/// How long [`Stream::open`] waits for the connection, the TLS handshake and the call to go out,
/// milliseconds.
pub const OPEN_TIMEOUT_MS: i32 = 30_000;

#[wasm_bindgen]
extern "C" {
    /// Calls `callback(reason)` after `ms`.
    #[wasm_bindgen(catch, js_name = setTimeout)]
    fn set_timeout(callback: &Function, ms: i32, reason: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_name = clearTimeout)]
    fn clear_timeout(id: &JsValue);

    /// The socket `connect()` returns.
    #[wasm_bindgen(extends = Object)]
    #[derive(Clone)]
    type Socket;

    #[wasm_bindgen(method, getter, catch)]
    fn readable(this: &Socket) -> Result<ReadableStream, JsValue>;

    #[wasm_bindgen(method, getter, catch)]
    fn writable(this: &Socket) -> Result<WritableStream, JsValue>;

    /// Resolves once the connection and the TLS handshake are done.
    #[wasm_bindgen(method, getter, catch)]
    fn opened(this: &Socket) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, catch)]
    fn close(this: &Socket) -> Result<Promise, JsValue>;
}

/// Ends a [`Stream`] from anywhere in the Worker: the stream's pending or next
/// [`Stream::next`] gives `Ok(None)` and its socket is closed. Cheap to clone.
#[derive(Debug, Clone, Default)]
pub struct Stop(Rc<RefCell<StopState>>);

#[derive(Debug, Default)]
struct StopState {
    stopped: bool,
    waker: Option<Waker>,
}

impl Stop {
    /// Ends the stream.
    pub fn stop(&self) {
        let waker = match self.0.try_borrow_mut() {
            Ok(mut state) => {
                state.stopped = true;
                state.waker.take()
            }
            Err(_) => None,
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Whether [`Stop::stop`] has been called.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.0.try_borrow().is_ok_and(|state| state.stopped)
    }

    fn register(&self, waker: &Waker) {
        if let Ok(mut state) = self.0.try_borrow_mut() {
            state.waker = Some(waker.clone());
        }
    }
}

/// One call on its own Worker socket. Dropping it closes the socket, which cancels the call.
pub struct Stream {
    socket: Socket,
    reader: ReadableStreamDefaultReader,
    writer: WritableStreamDefaultWriter,
    conn: Conn,
    /// The read in flight, kept so a dropped [`Stream::next`] loses no bytes.
    reading: Option<JsFuture>,
    /// The write in flight.
    writing: Option<JsFuture>,
    events: VecDeque<Event>,
    stop: Stop,
    done: bool,
}

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stream").field("queued", &self.events.len()).field("done", &self.done).finish_non_exhaustive()
    }
}

/// Closes its socket unless told it was opened, so dropping an [`Stream::open`] part way leaves no
/// connection behind.
struct Opening(Option<Socket>);

impl Drop for Opening {
    fn drop(&mut self) {
        if let Some(socket) = self.0.take() {
            let _closing = socket.close();
        }
    }
}

impl Stream {
    /// Opens a TLS socket to the call's host and port, waits for the handshake and sends the
    /// call, all within [`OPEN_TIMEOUT_MS`]. The server has the call once this returns.
    pub async fn open(call: &Call) -> Result<Stream, GrpcError> {
        let address = Object::new();
        set(&address, "hostname", &JsValue::from_str(call.host()))?;
        set(&address, "port", &JsValue::from(call.port()))?;
        let options = Object::new();
        set(&options, "secureTransport", &JsValue::from_str("on"))?;
        set(&options, "allowHalfOpen", &JsValue::FALSE)?;
        let socket = connect(&address, &options).map_err(failed("connect"))?;
        let mut opening = Opening(Some(socket.clone()));
        let timer = Timer::start(OPEN_TIMEOUT_MS);
        timer.first(socket.opened().map_err(failed("connect"))?).await.map_err(failed("connect"))?;
        let reader: ReadableStreamDefaultReader =
            socket.readable().map_err(failed("read"))?.get_reader().unchecked_into();
        let writer = socket.writable().map_err(failed("write"))?.get_writer().map_err(failed("write"))?;
        let mut conn = Conn::new(call);
        let bytes = Uint8Array::from(conn.output().as_slice());
        timer.first(writer.write_with_chunk(&bytes)).await.map_err(failed("write"))?;
        opening.0 = None;
        Ok(Stream {
            socket,
            reader,
            writer,
            conn,
            reading: None,
            writing: None,
            events: VecDeque::new(),
            stop: Stop::default(),
            done: false,
        })
    }

    /// A handle that ends this stream from elsewhere in the Worker.
    #[must_use]
    pub fn stopper(&self) -> Stop {
        self.stop.clone()
    }

    /// The next message's protobuf bytes. `Ok(None)` once the call has ended cleanly or was
    /// stopped; an `Err` says why it ended otherwise, once, and every call after the end gives
    /// `Ok(None)`. Cancel safe: the read and the write in flight are kept, so a dropped `next`
    /// loses nothing.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, GrpcError> {
        loop {
            if self.stop.is_stopped() {
                return Ok(self.stopped());
            }
            match self.events.pop_front() {
                Some(Event::Message(message)) => return Ok(Some(message)),
                Some(Event::End(result)) => {
                    self.finish();
                    return result.map(|()| None);
                }
                None => {}
            }
            if self.done {
                return Ok(None);
            }
            if self.writing.is_none() && self.conn.has_output() {
                let bytes = self.conn.output();
                self.writing = Some(JsFuture::from(self.writer.write_with_chunk(&Uint8Array::from(bytes.as_slice()))));
            }
            if let Some(writing) = self.writing.as_mut() {
                let written = until_stopped(&self.stop, writing).await;
                self.writing = None;
                match written {
                    None => return Ok(self.stopped()),
                    Some(Err(error)) => return Err(self.fail("write", &error)),
                    Some(Ok(_)) => continue,
                }
            }
            let reader = &self.reader;
            let reading = self.reading.get_or_insert_with(|| JsFuture::from(reader.read()));
            let read = until_stopped(&self.stop, reading).await;
            self.reading = None;
            let chunk = match read {
                None => return Ok(self.stopped()),
                Some(Err(error)) => return Err(self.fail("read", &error)),
                Some(Ok(chunk)) => chunk,
            };
            if Reflect::get(&chunk, &JsValue::from_str("done")).is_ok_and(|done| done.is_truthy()) {
                self.finish();
                return Err(GrpcError::Connection("the server closed the connection".to_owned()));
            }
            let bytes = Reflect::get(&chunk, &JsValue::from_str("value"))
                .ok()
                .and_then(|value| value.dyn_into::<Uint8Array>().ok())
                .map(|value| value.to_vec())
                .unwrap_or_default();
            let events = self.conn.feed(&bytes);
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

    /// Whether the call has ended or was stopped.
    #[must_use]
    pub const fn is_done(&self) -> bool {
        self.done
    }

    /// Marks the call over and closes the socket.
    fn finish(&mut self) {
        if !self.done {
            self.done = true;
            let _closing = self.socket.close();
        }
    }

    /// Over for good: what was read and not yet handed out is dropped.
    fn stopped(&mut self) -> Option<Vec<u8>> {
        self.events.clear();
        self.finish();
        None
    }

    fn fail(&mut self, doing: &str, error: &JsValue) -> GrpcError {
        self.finish();
        GrpcError::Connection(format!("{doing}: {}", said(error)))
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.finish();
    }
}

/// A `setTimeout` that rejects its promise once the time is up, cleared when dropped.
struct Timer {
    id: Option<JsValue>,
    late: Promise,
}

impl Timer {
    fn start(ms: i32) -> Timer {
        let mut id = None;
        let late = Promise::new(&mut |_, reject| id = set_timeout(&reject, ms, "no answer in time").ok());
        Timer { id, late }
    }

    /// `promise`'s value, or the timer's error if that comes first.
    async fn first(&self, promise: Promise) -> Result<JsValue, JsValue> {
        JsFuture::from(Promise::race(&Array::of2(&promise, &self.late))).await
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        if let Some(id) = &self.id {
            clear_timeout(id);
        }
    }
}

/// `future`'s output, or `None` once `stop` is stopped.
async fn until_stopped(stop: &Stop, future: &mut JsFuture) -> Option<Result<JsValue, JsValue>> {
    poll_fn(|cx| {
        if stop.is_stopped() {
            return Poll::Ready(None);
        }
        stop.register(cx.waker());
        Pin::new(&mut *future).poll(cx).map(Some)
    })
    .await
}

fn set(object: &Object, key: &str, value: &JsValue) -> Result<(), GrpcError> {
    Reflect::set(object, &JsValue::from_str(key), value).map(|_| ()).map_err(failed("connect"))
}

fn failed(doing: &'static str) -> impl Fn(JsValue) -> GrpcError {
    move |error| GrpcError::Connection(format!("{doing}: {}", said(&error)))
}

/// The text of a JS error: its `message`, a string as it is, or a fixed text.
fn said(error: &JsValue) -> String {
    Reflect::get(error, &JsValue::from_str("message"))
        .ok()
        .and_then(|message| message.as_string())
        .or_else(|| error.as_string())
        .unwrap_or_else(|| "an error with no message".to_owned())
}
