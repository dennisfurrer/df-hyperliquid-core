//! One server-streaming gRPC call over HTTP/2, with no I/O ([`Conn`]): the owner of a socket
//! writes what [`Conn::output`] gives, hands every byte read to [`Conn::feed`] and gets back the
//! call's [`Event`]s. Nothing here reads a clock or spawns a task, so the same code runs on native
//! targets, in the browser and in Cloudflare Workers.
//!
//! - **HTTP/2** (RFC 9113): one stream, id 1. The connection preface, the settings (push off,
//!   a large window and frame size), the request's headers and its one message go out at once.
//!   The server's settings are acknowledged, its pings answered, and the receive windows topped
//!   up as data is read. A reset (`RST_STREAM`) ends the call, and so does a `GOAWAY`, but for a
//!   graceful one, after which the server still finishes the call. The request waits for the room the
//!   server's own flow control leaves it.
//! - **HPACK**: requests are written with literal fields; answers are read in full.
//! - **gRPC** (the `application/grpc` protocol over HTTP/2): each message is one byte (compressed
//!   or not; compression is never asked for), a four-byte length and the protobuf bytes. The
//!   call's status is `grpc-status` in the trailers, or in the only header block when the server
//!   refuses at once.
//!
//! The server needs no ALPN: the client starts with the HTTP/2 preface (prior knowledge), which
//! is what a Cloudflare Worker's socket allows.

use crate::grpc::Call;
use crate::grpc::error::{Code, GrpcError};
use crate::grpc::hpack::{Decoder, indexed_name, new_name};

/// The largest message a call accepts; a larger one ends it. A BTC L4 snapshot is about 7 MB.
pub const MAX_MESSAGE: usize = 64 << 20;

/// The largest frame the server may send.
const MAX_FRAME: u32 = 1 << 20;
/// The receive window kept open, for the connection and the stream.
const WINDOW: u32 = (1 << 31) - 1;
/// HTTP/2's initial window, which the first window update raises to [`WINDOW`].
const INITIAL_WINDOW: u32 = 65_535;
/// Once this much has been read, both windows are topped up again.
const TOP_UP: u32 = 16 << 20;
/// The call's stream.
const STREAM: u32 = 1;
/// The largest frame a server takes before its settings say otherwise (RFC 9113, 6.5.2).
const SEND_FRAME: usize = 16_384;
/// The largest header block gathered; a longer one ends the call.
const MAX_BLOCK: usize = 64 << 10;
/// The client's connection preface (RFC 9113, 3.4).
const PREFACE: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";

const DATA: u8 = 0;
const HEADERS: u8 = 1;
const RST_STREAM: u8 = 3;
const SETTINGS: u8 = 4;
const PUSH_PROMISE: u8 = 5;
const PING: u8 = 6;
const GOAWAY: u8 = 7;
const WINDOW_UPDATE: u8 = 8;
const CONTINUATION: u8 = 9;

const END_STREAM: u8 = 0x1;
const ACK: u8 = 0x1;
const END_HEADERS: u8 = 0x4;
const PADDED: u8 = 0x8;
const PRIORITY: u8 = 0x20;

/// The settings this client sends: push off (2), the stream window (4), the frame size (5).
const SETTINGS_SENT: [(u16, u32); 3] = [(2, 0), (4, WINDOW), (5, MAX_FRAME)];

/// What a call gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// One message's protobuf bytes.
    Message(Vec<u8>),
    /// The call is over: `Ok` for `grpc-status` 0, else why. Nothing comes after it.
    End(Result<(), GrpcError>),
}

/// One call's HTTP/2 and gRPC state.
#[derive(Debug)]
pub struct Conn {
    out: Vec<u8>,
    input: Vec<u8>,
    /// A header block being gathered across frames, and whether it ends the stream.
    block: Vec<u8>,
    block_ends: bool,
    answered: bool,
    hpack: Decoder,
    message: Vec<u8>,
    unacked: u32,
    /// The rest of the request message, waiting for the server's windows.
    request: Vec<u8>,
    /// What the server lets this client send now: on the connection, and on the stream.
    connection_window: i64,
    stream_window: i64,
    initial_window: u32,
    ended: bool,
}

impl Conn {
    /// The call, its first bytes ready in [`Conn::output`]: the preface, the settings, a window
    /// update, the request's headers and its message.
    #[must_use]
    pub fn new(call: &Call) -> Self {
        let request = call.request();
        let mut conn = Conn {
            out: Vec::with_capacity(512 + request.len()),
            input: Vec::new(),
            block: Vec::new(),
            block_ends: false,
            answered: false,
            hpack: Decoder::new(),
            message: Vec::new(),
            unacked: 0,
            request: Vec::new(),
            connection_window: i64::from(INITIAL_WINDOW),
            stream_window: i64::from(INITIAL_WINDOW),
            initial_window: INITIAL_WINDOW,
            ended: false,
        };
        conn.out.extend_from_slice(PREFACE);
        let mut settings = Vec::with_capacity(6 * SETTINGS_SENT.len());
        for (id, value) in SETTINGS_SENT {
            settings.extend_from_slice(&id.to_be_bytes());
            settings.extend_from_slice(&value.to_be_bytes());
        }
        conn.frame(SETTINGS, 0, 0, &settings);
        conn.frame(WINDOW_UPDATE, 0, 0, &(WINDOW - INITIAL_WINDOW).to_be_bytes());
        let mut block = Vec::new();
        block.push(0x80 | 3); // :method POST, static entry 3
        block.push(0x80 | 7); // :scheme https, static entry 7
        indexed_name(&mut block, 4, call.path().as_bytes()); // :path
        indexed_name(&mut block, 1, format!("{}:{}", call.host(), call.port()).as_bytes()); // :authority
        indexed_name(&mut block, 31, b"application/grpc"); // content-type
        new_name(&mut block, b"te", b"trailers");
        for (name, value) in call.metadata() {
            new_name(&mut block, name.to_ascii_lowercase().as_bytes(), value.as_bytes());
        }
        let mut kind = HEADERS;
        let mut left = block.as_slice();
        while left.len() > SEND_FRAME {
            let (first, rest) = left.split_at(SEND_FRAME);
            conn.frame(kind, 0, STREAM, first);
            (kind, left) = (CONTINUATION, rest);
        }
        conn.frame(kind, END_HEADERS, STREAM, left);
        let mut body = Vec::with_capacity(5 + request.len());
        body.push(0);
        body.extend_from_slice(&u32::try_from(request.len()).unwrap_or(u32::MAX).to_be_bytes());
        body.extend_from_slice(request);
        conn.request = body;
        conn.send_request();
        conn
    }

    /// As much of the request message as the server's windows take now, the last frame ending the stream.
    fn send_request(&mut self) {
        while !self.request.is_empty() {
            let window = usize::try_from(self.connection_window.min(self.stream_window)).unwrap_or(0);
            let take = self.request.len().min(window).min(SEND_FRAME);
            if take == 0 {
                return;
            }
            let rest = self.request.split_off(take);
            let chunk = std::mem::replace(&mut self.request, rest);
            let flags = if self.request.is_empty() { END_STREAM } else { 0 };
            let sent = i64::try_from(take).unwrap_or(i64::MAX);
            self.connection_window = self.connection_window.saturating_sub(sent);
            self.stream_window = self.stream_window.saturating_sub(sent);
            self.frame(DATA, flags, STREAM, &chunk);
        }
    }

    fn frame(&mut self, kind: u8, flags: u8, stream: u32, payload: &[u8]) {
        let len = u32::try_from(payload.len()).unwrap_or(u32::MAX).to_be_bytes();
        self.out.extend_from_slice(&len[1..]);
        self.out.push(kind);
        self.out.push(flags);
        self.out.extend_from_slice(&stream.to_be_bytes());
        self.out.extend_from_slice(payload);
    }

    /// The bytes to send, taken: write all of them before reading on.
    pub fn output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out)
    }

    /// Whether there are bytes to send.
    #[must_use]
    pub fn has_output(&self) -> bool {
        !self.out.is_empty()
    }

    /// Whether the call is over: an [`Event::End`] has been given.
    #[must_use]
    pub const fn is_ended(&self) -> bool {
        self.ended
    }

    /// Bytes read from the socket, in any pieces, and the events they complete. Once an
    /// [`Event::End`] has been given, bytes are ignored and nothing more comes.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Event> {
        let mut events = Vec::new();
        if self.ended {
            return events;
        }
        self.input.extend_from_slice(bytes);
        let mut at = 0;
        while let Some(header) = self.input.get(at..at + 9) {
            let len = (usize::from(header[0]) << 16) | (usize::from(header[1]) << 8) | usize::from(header[2]);
            let (kind, flags) = (header[3], header[4]);
            let stream = u32::from_be_bytes([header[5], header[6], header[7], header[8]]) & 0x7fff_ffff;
            if len > MAX_FRAME as usize {
                self.end(&mut events, Err(GrpcError::Protocol(format!("a frame of {len} bytes"))));
                break;
            }
            let Some(payload) = self.input.get(at + 9..at + 9 + len) else { break };
            let payload = payload.to_vec();
            at += 9 + len;
            self.on_frame(kind, flags, stream, &payload, &mut events);
            if self.ended {
                break;
            }
        }
        self.input.drain(..at.min(self.input.len()));
        events
    }

    fn end(&mut self, events: &mut Vec<Event>, why: Result<(), GrpcError>) {
        if !self.ended {
            self.ended = true;
            self.input = Vec::new();
            self.message = Vec::new();
            events.push(Event::End(why));
        }
    }

    fn on_frame(&mut self, kind: u8, flags: u8, stream: u32, payload: &[u8], events: &mut Vec<Event>) {
        match kind {
            SETTINGS if flags & ACK == 0 => {
                for setting in payload.chunks_exact(6) {
                    if setting[..2] == [0, 4]
                        && let Some(window) = word(setting, 2)
                    {
                        self.stream_window += i64::from(window) - i64::from(self.initial_window);
                        self.initial_window = window;
                    }
                }
                self.frame(SETTINGS, ACK, 0, &[]);
                self.send_request();
            }
            WINDOW_UPDATE if stream == 0 || stream == STREAM => {
                let more = i64::from(word(payload, 0).unwrap_or(0) & 0x7fff_ffff);
                let window = if stream == 0 { &mut self.connection_window } else { &mut self.stream_window };
                *window = window.saturating_add(more);
                self.send_request();
            }
            PING if flags & ACK == 0 => self.frame(PING, ACK, 0, payload),
            GOAWAY => {
                let last = word(payload, 0).unwrap_or(0) & 0x7fff_ffff;
                let code = word(payload, 4).unwrap_or(0);
                if code == 0 && last >= STREAM {
                    return; // A graceful close: the server still finishes this stream (RFC 9113, 6.8).
                }
                let debug = String::from_utf8_lossy(payload.get(8..).unwrap_or_default()).trim_end().to_owned();
                self.end(events, Err(GrpcError::GoAway { code, debug }));
            }
            RST_STREAM if stream == STREAM => {
                let code = word(payload, 0).unwrap_or(0);
                self.end(events, Err(GrpcError::Reset(code)));
            }
            PUSH_PROMISE => self.end(events, Err(GrpcError::Protocol("a push, which was turned off".to_owned()))),
            HEADERS if stream == STREAM => {
                let Some(mut fields) = unpad(flags, payload) else {
                    return self.end(events, Err(GrpcError::Protocol("bad padding".to_owned())));
                };
                if flags & PRIORITY != 0 {
                    fields = fields.get(5..).unwrap_or_default();
                }
                self.block.clear();
                self.block.extend_from_slice(fields);
                self.block_ends = flags & END_STREAM != 0;
                if flags & END_HEADERS != 0 {
                    self.on_block(events);
                }
            }
            CONTINUATION if stream == STREAM => {
                if self.block.len() + payload.len() > MAX_BLOCK {
                    return self.end(events, Err(GrpcError::Protocol("headers too long".to_owned())));
                }
                self.block.extend_from_slice(payload);
                if flags & END_HEADERS != 0 {
                    self.on_block(events);
                }
            }
            DATA if stream == STREAM => {
                self.unacked = self.unacked.saturating_add(u32::try_from(payload.len()).unwrap_or(u32::MAX));
                let Some(data) = unpad(flags, payload) else {
                    return self.end(events, Err(GrpcError::Protocol("bad padding".to_owned())));
                };
                self.message.extend_from_slice(data);
                self.messages(events);
                if self.ended {
                    return;
                }
                if self.unacked >= TOP_UP {
                    let increment = self.unacked.to_be_bytes();
                    self.frame(WINDOW_UPDATE, 0, 0, &increment);
                    self.frame(WINDOW_UPDATE, 0, STREAM, &increment);
                    self.unacked = 0;
                }
                if flags & END_STREAM != 0 {
                    self.end(events, Err(GrpcError::NoStatus));
                }
            }
            _ => {}
        }
    }

    /// The whole gRPC messages in what the stream has sent so far.
    fn messages(&mut self, events: &mut Vec<Event>) {
        let mut at = 0;
        while let Some(prefix) = self.message.get(at..at + 5) {
            let compressed = prefix[0] != 0;
            let len = u32::from_be_bytes([prefix[1], prefix[2], prefix[3], prefix[4]]) as usize;
            if compressed {
                return self.end(events, Err(GrpcError::Protocol("a compressed message".to_owned())));
            }
            if len > MAX_MESSAGE {
                return self.end(events, Err(GrpcError::Protocol(format!("a message of {len} bytes"))));
            }
            let Some(body) = self.message.get(at + 5..at + 5 + len) else {
                // Room for the rest at once, not grown frame by frame.
                let have = self.message.len() - at;
                self.message.reserve(len + 5 - have);
                break;
            };
            events.push(Event::Message(body.to_vec()));
            at += 5 + len;
        }
        self.message.drain(..at.min(self.message.len()));
    }

    /// A whole header block: the answer's headers, or the trailers with the call's status.
    fn on_block(&mut self, events: &mut Vec<Event>) {
        let block = std::mem::take(&mut self.block);
        let Some(fields) = self.hpack.decode(&block) else {
            return self.end(events, Err(GrpcError::Protocol("unreadable headers".to_owned())));
        };
        let get = |name: &str| fields.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
        if !self.answered {
            if !self.block_ends && get(":status").is_some_and(|status| status.len() == 3 && status.starts_with('1')) {
                return; // An interim answer; the final one follows (RFC 9113, 8.1).
            }
            self.answered = true;
            // The HTTP status says how the call ended only when there is no gRPC one.
            if get("grpc-status").is_none()
                && let Some(status) = get(":status").filter(|status| *status != "200")
            {
                let status = status.parse().unwrap_or(0);
                return self.end(events, Err(GrpcError::Http(status)));
            }
        }
        if let Some(status) = get("grpc-status") {
            let why = match status.trim().parse::<u32>().ok().map(Code::from_u32) {
                Some(None) if !self.message.is_empty() => {
                    Err(GrpcError::Protocol("the stream ended inside a message".to_owned()))
                }
                Some(None) => Ok(()),
                Some(Some(code)) => {
                    Err(GrpcError::Status { code, message: unescape(get("grpc-message").unwrap_or("")) })
                }
                None => Err(GrpcError::Protocol(format!("grpc-status {status}"))),
            };
            return self.end(events, why);
        }
        if self.block_ends {
            self.end(events, Err(GrpcError::NoStatus));
        }
    }
}

/// The big-endian `u32` at `at`.
fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let word: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_be_bytes(word))
}

/// A padded frame's payload without its padding.
fn unpad(flags: u8, payload: &[u8]) -> Option<&[u8]> {
    if flags & PADDED == 0 {
        return Some(payload);
    }
    let pad = usize::from(*payload.first()?);
    payload.get(1..payload.len().checked_sub(pad)?)
}

/// `grpc-message` is percent-encoded; a `%` not followed by two hex digits is kept as it is.
fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let hex = bytes
            .get(at + 1..at + 3)
            .filter(|pair| pair.iter().all(u8::is_ascii_hexdigit))
            .and_then(|pair| std::str::from_utf8(pair).ok());
        match (byte, hex.and_then(|pair| u8::from_str_radix(pair, 16).ok())) {
            (b'%', Some(decoded)) => {
                out.push(decoded);
                at += 3;
            }
            _ => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
#[path = "tests/conn.rs"]
mod tests;
