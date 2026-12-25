//! Why a call ended without finishing cleanly: a gRPC status from the server ([`Code`]), or a
//! fault in HTTP/2, the connection or a message ([`GrpcError`]).

use std::fmt;

use crate::grpc::proto::BadWire;

/// A gRPC status code other than `OK` (0), as `grpc-status` carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Code {
    /// 1: the call was cancelled, usually by the client.
    Cancelled,
    /// 2: an error the server did not classify.
    Unknown,
    /// 3: the request is malformed: an empty required field, a blank or `*` coin, a list too long,
    /// or an unknown coin where the stream checks coins. Sending it again fails again.
    InvalidArgument,
    /// 4: on Dwellir, the client read too slowly or stopped reading. Resubscribe and read faster.
    DeadlineExceeded,
    /// 5: not found.
    NotFound,
    /// 6: already exists.
    AlreadyExists,
    /// 7: the key may not use this call.
    PermissionDenied,
    /// 8: a quota or capacity ran out. Try again after a wait.
    ResourceExhausted,
    /// 9: the feature asked for is not available on this endpoint.
    FailedPrecondition,
    /// 10: on Dwellir, the stream lost frames or its state was reset. Resubscribe, and rebuild
    /// from the new snapshot where the stream opens with one.
    Aborted,
    /// 11: out of range.
    OutOfRange,
    /// 12: the server does not have this method.
    Unimplemented,
    /// 13: an internal error on the server.
    Internal,
    /// 14: on Dwellir, the view is not ready, its data is stale, or no new records came before
    /// the stream's timeout. Resubscribe.
    Unavailable,
    /// 15: the stream lost records.
    DataLoss,
    /// 16: no key, or a key the server does not accept.
    Unauthenticated,
    /// A code outside 1 to 16.
    Other(u32),
}

impl Code {
    /// The code for `grpc-status`; `None` for 0, which is `OK`.
    #[must_use]
    pub const fn from_u32(code: u32) -> Option<Code> {
        Some(match code {
            0 => return None,
            1 => Code::Cancelled,
            2 => Code::Unknown,
            3 => Code::InvalidArgument,
            4 => Code::DeadlineExceeded,
            5 => Code::NotFound,
            6 => Code::AlreadyExists,
            7 => Code::PermissionDenied,
            8 => Code::ResourceExhausted,
            9 => Code::FailedPrecondition,
            10 => Code::Aborted,
            11 => Code::OutOfRange,
            12 => Code::Unimplemented,
            13 => Code::Internal,
            14 => Code::Unavailable,
            15 => Code::DataLoss,
            16 => Code::Unauthenticated,
            other => Code::Other(other),
        })
    }

    /// The number `grpc-status` carries.
    #[must_use]
    pub const fn number(self) -> u32 {
        match self {
            Code::Cancelled => 1,
            Code::Unknown => 2,
            Code::InvalidArgument => 3,
            Code::DeadlineExceeded => 4,
            Code::NotFound => 5,
            Code::AlreadyExists => 6,
            Code::PermissionDenied => 7,
            Code::ResourceExhausted => 8,
            Code::FailedPrecondition => 9,
            Code::Aborted => 10,
            Code::OutOfRange => 11,
            Code::Unimplemented => 12,
            Code::Internal => 13,
            Code::Unavailable => 14,
            Code::DataLoss => 15,
            Code::Unauthenticated => 16,
            Code::Other(other) => other,
        }
    }

    /// The name gRPC gives the code, such as `UNAVAILABLE`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Code::Cancelled => "CANCELLED",
            Code::Unknown => "UNKNOWN",
            Code::InvalidArgument => "INVALID_ARGUMENT",
            Code::DeadlineExceeded => "DEADLINE_EXCEEDED",
            Code::NotFound => "NOT_FOUND",
            Code::AlreadyExists => "ALREADY_EXISTS",
            Code::PermissionDenied => "PERMISSION_DENIED",
            Code::ResourceExhausted => "RESOURCE_EXHAUSTED",
            Code::FailedPrecondition => "FAILED_PRECONDITION",
            Code::Aborted => "ABORTED",
            Code::OutOfRange => "OUT_OF_RANGE",
            Code::Unimplemented => "UNIMPLEMENTED",
            Code::Internal => "INTERNAL",
            Code::Unavailable => "UNAVAILABLE",
            Code::DataLoss => "DATA_LOSS",
            Code::Unauthenticated => "UNAUTHENTICATED",
            Code::Other(_) => "OTHER",
        }
    }

    /// Whether the same call made again may work: `ABORTED`, `UNAVAILABLE`, `DEADLINE_EXCEEDED`,
    /// `RESOURCE_EXHAUSTED` (after a wait), `DATA_LOSS`, `INTERNAL` and `UNKNOWN`. A refused
    /// request, key or method fails again.
    #[must_use]
    pub const fn resubscribe(self) -> bool {
        matches!(
            self,
            Code::Aborted
                | Code::Unavailable
                | Code::DeadlineExceeded
                | Code::ResourceExhausted
                | Code::DataLoss
                | Code::Internal
                | Code::Unknown
        )
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Code::Other(code) => write!(f, "gRPC status {code}"),
            code => f.write_str(code.name()),
        }
    }
}

/// Why a call ended other than with `grpc-status` 0, or why it could not start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GrpcError {
    /// The server ended the call with this status and its `grpc-message`, percent-decoded.
    #[error("{code}: {message}")]
    Status {
        /// The status code.
        code: Code,
        /// The server's message; empty when it sent none.
        message: String,
    },
    /// The server answered with an HTTP status other than 200.
    #[error("the server answered HTTP {0}")]
    Http(u16),
    /// The server reset the call's stream (`RST_STREAM`) with this HTTP/2 error code.
    #[error("the server reset the stream (HTTP/2 error {0})")]
    Reset(u32),
    /// The server closed the connection (`GOAWAY`) with this HTTP/2 error code and its text, and does
    /// not finish the call.
    #[error("the server closed the connection (HTTP/2 error {code}) {debug}")]
    GoAway {
        /// The HTTP/2 error code; 0 for a graceful close that came before the server took the call.
        code: u32,
        /// The text the server sent with it.
        debug: String,
    },
    /// The stream ended without `grpc-status`.
    #[error("the stream ended without a gRPC status")]
    NoStatus,
    /// The server broke HTTP/2 or gRPC framing: a frame or message too large, bad padding,
    /// unreadable headers, a compressed message or a push.
    #[error("protocol error: {0}")]
    Protocol(String),
    /// The connection failed: connecting, TLS, a read or a write, or the server closed it.
    #[error("connection: {0}")]
    Connection(String),
    /// A message arrived but did not read as the type asked for.
    #[error(transparent)]
    BadMessage(#[from] BadMessage),
}

impl GrpcError {
    /// The gRPC status code, when the server ended the call with one.
    #[must_use]
    pub const fn code(&self) -> Option<Code> {
        match self {
            GrpcError::Status { code, .. } => Some(*code),
            _ => None,
        }
    }

    /// Whether making the call again may work: a status for which [`Code::resubscribe`] holds,
    /// every connection fault (`GOAWAY`, a reset, a stream without a status, a closed or failed
    /// connection), and HTTP 429, 502, 503 and 504. Not for another HTTP status, a protocol error or
    /// an unreadable message, which would come again.
    #[must_use]
    pub const fn resubscribe(&self) -> bool {
        match self {
            GrpcError::Status { code, .. } => code.resubscribe(),
            GrpcError::Reset(_) | GrpcError::GoAway { .. } | GrpcError::NoStatus | GrpcError::Connection(_) => true,
            // What gRPC maps to `UNAVAILABLE`: a proxy's answer while the service is away or busy.
            GrpcError::Http(status) => matches!(*status, 429 | 502 | 503 | 504),
            GrpcError::Protocol(_) | GrpcError::BadMessage(_) => false,
        }
    }
}

/// A message that did not read as the type asked for.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unreadable {message}: {why}")]
#[non_exhaustive]
pub struct BadMessage {
    /// The protobuf message type, such as `L2BookUpdate`.
    pub message: &'static str,
    /// What was wrong.
    pub why: String,
}

impl BadMessage {
    pub(crate) fn new(message: &'static str, why: impl Into<String>) -> Self {
        BadMessage { message, why: why.into() }
    }

    pub(crate) fn wire(message: &'static str, error: BadWire) -> Self {
        BadMessage::new(message, error.to_string())
    }
}
