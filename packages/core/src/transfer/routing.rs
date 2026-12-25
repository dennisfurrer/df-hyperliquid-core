//! `usdcRouting`: which way USDC goes in and out of Hyperliquid now, by the venue's own bridge
//! ([`bridge`](crate::transfer::bridge)) or by Circle's CCTP. The docs do not list the read; the shape
//! is what mainnet answered on 2026-12-24, when deposits went by CCTP and withdrawals by the bridge.

use crate::client::{ApiError, Transport, info, info_request};
use serde::{Deserialize, Deserializer};

/// `{"type":"usdcRouting"}`.
#[must_use]
pub fn usdc_routing_request() -> String {
    info_request("usdcRouting", &[])
}

/// Which way the venue's own interface sends USDC now.
pub async fn usdc_routing(transport: &impl Transport) -> Result<UsdcRouting, ApiError> {
    info(transport, usdc_routing_request()).await
}

/// `usdcRouting`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct UsdcRouting {
    /// How USDC comes in (`depositRoute`).
    pub deposit_route: UsdcRoute,
    /// How USDC goes out (`withdrawalRoute`).
    pub withdrawal_route: UsdcRoute,
}

/// One way USDC moves between chains.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum UsdcRoute {
    /// `bridge`: Hyperliquid's bridge on Arbitrum.
    Bridge,
    /// `cctp`: Circle's Cross-Chain Transfer Protocol.
    Cctp,
    /// A route this build does not know, kept as spelled.
    Other(String),
}

/// From the venue's spelling.
impl<'de> Deserialize<'de> for UsdcRoute {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(deserializer)?.as_str() {
            "bridge" => UsdcRoute::Bridge,
            "cctp" => UsdcRoute::Cctp,
            other => UsdcRoute::Other(other.to_owned()),
        })
    }
}
