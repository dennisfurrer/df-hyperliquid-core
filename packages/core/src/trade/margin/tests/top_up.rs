//! Margin added to reach a leverage, only on an isolated position.

use super::*;
use crate::trade::ticket_support::*;

#[test]
fn an_isolated_position_is_topped_up_to_a_leverage() {
    let topped = top_up(&tsla(), dec("-2"), MarginMode::Isolated, dec("2.50"));
    assert_eq!(topped.as_ref().map(|top| (top.asset(), top.leverage())), Ok((tsla().asset(), dec("2.5"))));
    assert_eq!(wire(topped), r#"{"type":"topUpIsolatedOnlyMargin","asset":110001,"leverage":"2.5"}"#);
    for (market, position, mode, leverage, refused) in [
        (tsla(), "2", MarginMode::Cross, "2.5", Refusal::CrossPosition),
        (tsla(), "0", MarginMode::Isolated, "2.5", Refusal::NoPosition),
        (hype(), "2", MarginMode::Isolated, "2.5", Refusal::Spot("margin")),
        (tsla(), "2", MarginMode::Isolated, "0", Refusal::Trade(TradeError::TargetLeverage(Dec::ZERO))),
    ] {
        assert_eq!(top_up(&market, dec(position), mode, dec(leverage)), Err(refused));
    }
}
