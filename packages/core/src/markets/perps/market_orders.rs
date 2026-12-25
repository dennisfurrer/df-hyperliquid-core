//! `maxMarketOrderNtls`: the most one market order on the main perp dex may be worth, by the coin's
//! maximum leverage. The docs do not list the read; the shape is what mainnet answered on 2026-12-24.

use crate::client::{ApiError, Transport, info, info_request};
use crate::utils::Dec;

/// `{"type":"maxMarketOrderNtls"}`.
#[must_use]
pub fn max_market_order_ntls_request() -> String {
    info_request("maxMarketOrderNtls", &[])
}

/// `[max leverage, notional]` pairs, the highest leverage first: a coin of at least that leverage
/// takes a market order of up to that much USDC. [`max_market_order_ntl`] picks a coin's.
pub async fn max_market_order_ntls(transport: &impl Transport) -> Result<Vec<(u32, Dec)>, ApiError> {
    info(transport, max_market_order_ntls_request()).await
}

/// The most a market order may be worth, in USDC, on a coin whose maximum leverage is `max_leverage`.
#[must_use]
pub fn max_market_order_ntl(limits: &[(u32, Dec)], max_leverage: u32) -> Option<Dec> {
    limits.iter().filter(|(least, _)| *least <= max_leverage).max_by_key(|(least, _)| *least).map(|(_, most)| *most)
}

#[cfg(test)]
#[path = "tests/market_orders.rs"]
mod tests;
