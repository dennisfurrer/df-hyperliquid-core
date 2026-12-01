//! gRPC server-streaming calls, built for Dwellir's `MarketStreaming` service (feature `grpc`):
//! the venue's websocket channels as gRPC streams, which for BTC's book arrive earlier than the
//! same book over a websocket ([`crate::dwellir`]).
//!
//! - [`Call`]: one call, where it goes and its request, with a constructor for each Dwellir
//!   method this crate reads ([`Call::l2_book`], [`Call::bbo`], [`Call::trades`],
//!   [`Call::user_fills`], [`Call::liquidation_fills`], [`Call::l4_book`]).
//! - [`Conn`]: HTTP/2 and gRPC for one call, with no I/O and no clock, so it runs on any target.
//!   Write [`Conn::output`] to a TLS socket, give it every byte read with [`Conn::feed`], and take
//!   each [`Event`].
//! - [`market`]: the messages read into this crate's types ([`market::L2BookUpdate`] holds a
//!   [`crate::markets::Book`], and so on), through [`market::Message::decode`].
//! - [`proto`]: the protobuf wire format the requests and messages use.
//! - The sockets: `client::native::grpc::Stream` with the `native` feature (tokio and rustls),
//!   and `client::workers::Stream` with the `workers` feature (a Cloudflare Worker's `connect()`).
//!   Neither offers ALPN; the server takes HTTP/2 without it.
//!
//! A call does not reconnect. When it ends with an error for which [`GrpcError::resubscribe`]
//! holds (`ABORTED`, `UNAVAILABLE`, a closed connection), or ends cleanly, make the call again.
//! `StreamL2Book` and `StreamBbo` open with the current state, so nothing is lost; trades and fills
//! are live only, and a [`market::FillsUpdate::sequence`] gap shows a loss. The server sends no
//! heartbeats: a quiet stream is not a dead one, so a caller that wants a timeout sets its own.

pub mod call;
pub mod conn;
pub mod error;
mod hpack;
pub mod market;
pub mod proto;

pub use call::{Call, L2BookRequest};
pub use conn::{Conn, Event, MAX_MESSAGE};
pub use error::{BadMessage, Code, GrpcError};
pub use market::{
    BboUpdate, FillRecord, FillsUpdate, L2BookUpdate, L4BookUpdate, L4Diff, L4Order, L4Snapshot, Message, TradeRecord,
    TradesUpdate,
};
