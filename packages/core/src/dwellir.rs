//! Dwellir's Hyperliquid endpoints: where each one is and how the API key is given. Dwellir is a
//! node provider that serves mainnet three ways, each needing a key:
//!
//! - **gRPC** ([`GRPC_HOST`], the key in the [`KEY_HEADER`] header): `MarketStreaming`, the
//!   venue's websocket channels as server-streaming calls. With the `grpc` feature,
//!   [`crate::grpc::Call`] builds the calls and [`crate::grpc::market`] reads their messages.
//!   Measured for BTC on 2026-12-01: `StreamL2Book` sent 14.1 books a second with 20 levels a
//!   side, about 100 ms earlier at the median than the same book on Dwellir's websocket;
//!   `StreamBbo` sent about 8 frames a second.
//! - **Order book websocket** ([`book_ws_url`]): the venue's own websocket protocol, so a
//!   [`crate::live::Session`] runs over it unchanged with `Feed::start_at`. It sends a full
//!   20-level `l2Book` on every block, about 14 a second for BTC, and answers no `ping`.
//! - **Info** ([`info_url`]): the venue's `/info` protocol, for
//!   [`crate::Client::with_info_url`].
//!
//! Only mainnet is served. The key is a secret: these functions put it where Dwellir reads it and
//! nowhere else, and nothing in this crate prints it.

/// The gRPC server's host name. It speaks HTTP/2 over TLS without ALPN.
pub const GRPC_HOST: &str = "api-hyperliquid-mainnet-grpc.n.dwellir.com";

/// The gRPC server's port.
pub const GRPC_PORT: u16 = 443;

/// The header every gRPC call carries the API key in.
pub const KEY_HEADER: &str = "x-api-key";

/// The gRPC service that streams market data: a call's path is this, `/` and the method name.
pub const MARKET_STREAMING: &str = "/hyperliquid_l1_gateway.v3.MarketStreaming";

/// The order book websocket's origin; the key goes in the path between it and `/ws`.
pub const BOOK_WS_ORIGIN: &str = "wss://api-hyperliquid-mainnet-orderbook.n.dwellir.com";

/// The info endpoint's origin; the key goes in the path between it and `/info`.
pub const INFO_ORIGIN: &str = "https://api-hyperliquid-mainnet-info.n.dwellir.com";

/// `wss://api-hyperliquid-mainnet-orderbook.n.dwellir.com/{key}/ws`: Dwellir's order book
/// websocket. It takes the venue's subscribe frames, such as
/// `{"method":"subscribe","subscription":{"type":"l2Book","coin":"BTC"}}`, and sends the venue's
/// frames: a full 20-level `l2Book` on every block, about 14 a second for BTC. It answers no
/// `ping`. Hand the URL to `Feed::start_at` with a [`crate::live::Session`]. The session counts
/// any data as a sign the socket is open, so a busy subscription keeps it open; a socket that sends
/// nothing for the session's `silent_ms` (60 s by default) is taken as dead and dialled again.
///
/// Characters other than ASCII letters, digits, `-` and `_` are dropped from `key`, so the key
/// cannot change the rest of the path.
#[must_use]
pub fn book_ws_url(key: &str) -> String {
    format!("{BOOK_WS_ORIGIN}/{}/ws", path_safe(key))
}

/// `https://api-hyperliquid-mainnet-info.n.dwellir.com/{key}/info`: Dwellir's info endpoint, the
/// venue's `/info` protocol (`POST` a JSON request). Give it to
/// [`crate::Client::with_info_url`] so a client's reads go there; actions still go to the
/// venue's `/exchange`.
///
/// Characters other than ASCII letters, digits, `-` and `_` are dropped from `key`, as for
/// [`book_ws_url`].
#[must_use]
pub fn info_url(key: &str) -> String {
    format!("{INFO_ORIGIN}/{}/info", path_safe(key))
}

/// The key with every character that could end or change a URL path dropped.
fn path_safe(key: &str) -> String {
    key.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect()
}

#[cfg(test)]
#[path = "tests/dwellir.rs"]
mod tests;
