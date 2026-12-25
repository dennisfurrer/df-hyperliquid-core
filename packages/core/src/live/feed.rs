//! What a socket feed hands back and why it refuses, the same for the native and the browser
//! feed (`client::native::Feed`, `client::web::Feed`).

use crate::live::{BadFrame, Frame, Refused, Retry};

/// What a feed hands back, in the order it happened.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// The socket opened and everything wanted was subscribed again.
    Opened,
    /// Boxed: a frame is large and most events are not frames.
    Frame(Box<Frame>),
    /// A frame that did not read. The socket is still alive.
    Unreadable(BadFrame),
    /// The socket closed, or could not open. The feed dials again after
    /// `retry.after_ms`; the posts in `retry.unanswered` may or may not have
    /// landed, so read the account to find out.
    Closed {
        /// Why it closed or did not open, as the socket gave it.
        reason: String,
        /// When to dial again, the posts left unanswered, and any subscription the feed stopped sending
        /// because the venue closes the socket on its coin (`retry.held`).
        retry: Retry,
    },
}

/// An event with when it arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Arrived {
    /// The event.
    pub event: Event,
    /// When the feed got it, in Unix milliseconds by the system clock. A program that falls behind
    /// takes events long after they arrived.
    pub at_ms: u64,
    /// For a frame, read or not, the text it arrived as.
    pub text: Option<String>,
}

/// Why a feed would not send something, or stopped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FeedError {
    /// The session refused it; nothing was sent.
    #[error(transparent)]
    Refused(#[from] Refused),
    /// The feed is gone for good. In the browser this also means the runtime gave no timer
    /// (no `setTimeout`, or one that threw), so the feed could not keep its time.
    #[error("the feed has stopped")]
    Stopped,
}
