//! One server-streaming gRPC call ([`Call`]): where it goes, its metadata and its request
//! message, with constructors for Dwellir's `MarketStreaming` methods. Field numbers are those of
//! Dwellir's `hyperliquid_l1_gateway.v3` proto.

use std::fmt;

use crate::dwellir::{GRPC_HOST, GRPC_PORT, KEY_HEADER, MARKET_STREAMING};
use crate::grpc::proto::Writer;
use crate::markets::book::Precision;
use crate::utils::Address;

/// One server-streaming call: the host and port to open TLS to, the method's path, the metadata
/// headers beside gRPC's own, and the request message's protobuf bytes. Its `Debug` names the
/// metadata headers but never shows their values, which hold the API key.
#[derive(Clone, PartialEq, Eq)]
pub struct Call {
    host: String,
    port: u16,
    path: String,
    metadata: Vec<(String, String)>,
    request: Vec<u8>,
}

impl fmt::Debug for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.metadata.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("Call")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("path", &self.path)
            .field("metadata", &names)
            .field("request_len", &self.request.len())
            .finish()
    }
}

impl Call {
    /// A call to `path` (`/<package>.<Service>/<Method>`) on `host` and `port`, sending
    /// `request`, an encoded protobuf message, with no metadata.
    #[must_use]
    pub fn new(host: impl Into<String>, port: u16, path: impl Into<String>, request: Vec<u8>) -> Self {
        Call { host: host.into(), port, path: path.into(), metadata: Vec::new(), request }
    }

    /// The same call with one more metadata header. The name is sent in lower case, as HTTP/2
    /// requires.
    #[must_use]
    pub fn with_metadata(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.push((name.into(), value.into()));
        self
    }

    /// A call to a method of Dwellir's `MarketStreaming` service, such as `StreamL2Book`, with
    /// `key` (trimmed) in the [`KEY_HEADER`] header.
    #[must_use]
    pub fn dwellir(key: &str, method: &str, request: Vec<u8>) -> Self {
        Call::new(GRPC_HOST, GRPC_PORT, format!("{MARKET_STREAMING}/{method}"), request)
            .with_metadata(KEY_HEADER, key.trim())
    }

    /// `StreamL2Book`: one coin's book, read with [`crate::grpc::market::L2BookUpdate`]. The
    /// first message is the current book; then one full book per coalesce window (about every
    /// block), so `block_number` may skip.
    #[must_use]
    pub fn l2_book(key: &str, request: &L2BookRequest) -> Self {
        Call::dwellir(key, "StreamL2Book", request.encode())
    }

    /// `StreamBbo`: the best bid and offer of 1 to 20 coins, read with
    /// [`crate::grpc::market::BboUpdate`]. The first messages are each coin's current top of
    /// book; then a message only when a coin's top of book changes.
    #[must_use]
    pub fn bbo(key: &str, coins: &[&str]) -> Self {
        let mut request = Writer::new();
        for coin in coins {
            request.string(1, coin);
        }
        Call::dwellir(key, "StreamBbo", request.into_bytes())
    }

    /// `StreamTrades`: the trades of 1 to 20 coins, one message per block and coin, read with
    /// [`crate::grpc::market::TradesUpdate`]. With `users`, only trades in which one of them is
    /// a counterparty. Live only: there is no opening snapshot.
    #[must_use]
    pub fn trades(key: &str, coins: &[&str], users: &[Address]) -> Self {
        let mut request = Writer::new();
        for coin in coins {
            request.string(1, coin);
        }
        for user in users {
            request.string(2, &user.to_hex());
        }
        Call::dwellir(key, "StreamTrades", request.into_bytes())
    }

    /// `StreamUserFills`: the fills of `user`'s own account, one message per block, read with
    /// [`crate::grpc::market::FillsUpdate`]. `coins` narrows them; empty is every coin. Live only.
    #[must_use]
    pub fn user_fills(key: &str, user: Address, coins: &[&str]) -> Self {
        let mut request = Writer::new();
        request.string(1, &user.to_hex());
        for coin in coins {
            request.string(2, coin);
        }
        Call::dwellir(key, "StreamUserFills", request.into_bytes())
    }

    /// `StreamLiquidationFills`: the fills produced by liquidations, read with
    /// [`crate::grpc::market::FillsUpdate`]. `coins` and `liquidated_users` narrow them; empty is
    /// every coin and account. A message comes every block, with or without fills. Live only.
    #[must_use]
    pub fn liquidation_fills(key: &str, coins: &[&str], liquidated_users: &[Address]) -> Self {
        let mut request = Writer::new();
        for coin in coins {
            request.string(1, coin);
        }
        for user in liquidated_users {
            request.string(2, &user.to_hex());
        }
        Call::dwellir(key, "StreamLiquidationFills", request.into_bytes())
    }

    /// `StreamL4Book`: every resting order of one coin with its owner, read with
    /// [`crate::grpc::market::L4BookUpdate`]. The first message is a snapshot (about 7 MB for
    /// BTC), then one diff per block; a later snapshot replaces the book. `mirror` asks for the
    /// synthetic orders that mirror a HIP-4 outcome's other side; `None` leaves Dwellir's default,
    /// which is on.
    #[must_use]
    pub fn l4_book(key: &str, coin: &str, mirror: Option<bool>) -> Self {
        let mut request = Writer::new();
        request.string(1, coin);
        if let Some(mirror) = mirror {
            request.bool(2, mirror);
        }
        Call::dwellir(key, "StreamL4Book", request.into_bytes())
    }

    /// The host TLS is opened to.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port TLS is opened to.
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// `/<package>.<Service>/<Method>`.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The metadata headers, in the order they are sent. They may hold an API key.
    #[must_use]
    pub fn metadata(&self) -> &[(String, String)] {
        &self.metadata
    }

    /// The request message's protobuf bytes.
    #[must_use]
    pub fn request(&self) -> &[u8] {
        &self.request
    }
}

/// `L2BookRequest`: one coin's book, its depth and its price bucketing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct L2BookRequest {
    /// The coin, as the venue names it: `BTC`, `xyz:XYZ100`, `@107`, `#14730`.
    pub coin: String,
    /// Levels a side; `None` is 20, and `Some(0)` the full depth where the endpoint has it.
    pub n_levels: Option<u32>,
    /// Significant figures prices are bucketed to (`nSigFigs`, 2 to 5); `None` is full precision.
    pub n_sig_figs: Option<u32>,
    /// The step in the last figure at five figures (1, 2 or 5).
    pub mantissa: Option<u64>,
    /// When true, no message is sent for a block that leaves the levels unchanged.
    pub strict: Option<bool>,
}

impl L2BookRequest {
    /// `coin` at Dwellir's defaults: 20 levels a side, full precision, every window.
    #[must_use]
    pub fn new(coin: impl Into<String>) -> Self {
        L2BookRequest { coin: coin.into(), n_levels: None, n_sig_figs: None, mantissa: None, strict: None }
    }

    /// The same request with `levels` a side.
    #[must_use]
    pub const fn levels(mut self, levels: u32) -> Self {
        self.n_levels = Some(levels);
        self
    }

    /// The same request bucketed as `precision`, the `nSigFigs` and `mantissa` of the venue's
    /// `l2Book`.
    #[must_use]
    pub fn precision(mut self, precision: Precision) -> Self {
        let (figures, step) = precision.parts();
        self.n_sig_figs = figures;
        self.mantissa = step.map(u64::from);
        self
    }

    /// The same request with `strict` set.
    #[must_use]
    pub const fn strict(mut self, strict: bool) -> Self {
        self.strict = Some(strict);
        self
    }

    /// The protobuf bytes: coin 1, n_levels 2, n_sig_figs 3, mantissa 4, strict 5. A field that
    /// is `Some` is written even when zero, since each is `optional` in the proto.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut request = Writer::new();
        request.string(1, &self.coin);
        if let Some(levels) = self.n_levels {
            request.uint(2, u64::from(levels));
        }
        if let Some(figures) = self.n_sig_figs {
            request.uint(3, u64::from(figures));
        }
        if let Some(mantissa) = self.mantissa {
            request.uint(4, mantissa);
        }
        if let Some(strict) = self.strict {
            request.bool(5, strict);
        }
        request.into_bytes()
    }
}

#[cfg(test)]
#[path = "tests/call.rs"]
mod tests;
