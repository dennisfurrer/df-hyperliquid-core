//! The market order limits as mainnet answered them, 2026-12-24.

use super::*;

const LIMITS: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/perps/max_market_order_ntls_mainnet.json"));

/// A coin takes the limit of the highest leverage step it reaches: 40x BTC the 25x one.
#[test]
fn a_market_order_s_limit_goes_by_the_coin_s_leverage() {
    let limits: Vec<(u32, Dec)> = serde_json::from_str(LIMITS).unwrap();
    for (leverage, most) in
        [(40, "30000000"), (25, "30000000"), (20, "5000000"), (10, "2000000"), (5, "500000"), (1, "500000")]
    {
        assert_eq!(max_market_order_ntl(&limits, leverage), Dec::parse(most).ok(), "{leverage}x");
    }
    assert_eq!((max_market_order_ntl(&limits, 0), max_market_order_ntl(&[], 40)), (None, None));
}
