//! A TWAP: 5 minutes to 7 days, at least $100 at its reference (the venue's order types page), no
//! notional without a reference to size it at, and the prices it may wait for and be held to.

use super::*;
use crate::trade::orders::twap;
use crate::trade::ticket_support::*;
use crate::trade::*;

#[test]
fn a_twap_runs_five_minutes_to_seven_days_and_totals_at_least_a_hundred() {
    let at = |amount: Amount, minutes: u32| TwapIntent::new(Side::Buy, amount, minutes).at(dec("84000"));
    let sized = |size: &str| Amount::Size(dec(size));
    assert_eq!(
        wire(twap(&btc(), &at(sized("0.01"), 30))),
        r#"{"type":"twapOrder","twap":{"a":0,"b":true,"s":"0.01","r":false,"m":30,"t":false}}"#
    );
    let mut reducing = TwapIntent::new(Side::Sell, sized("1"), 5);
    reducing.reduce_only = true;
    for (market, intent, refused) in [
        (btc(), at(sized("0.01"), 4), Refusal::Trade(TradeError::TwapMinutes(4))),
        (btc(), at(sized("0.01"), 10_081), Refusal::Trade(TradeError::TwapMinutes(10_081))),
        (
            btc(),
            at(sized("0.001"), 30),
            Refusal::UnderMinimum { size: dec("0.001"), price: dec("84000"), minimum: MINIMUM_TWAP_VALUE },
        ),
        (btc(), TwapIntent::new(Side::Buy, Amount::Notional(dec("500")), 30), Refusal::NoReference),
        (hype(), reducing, Refusal::Spot("reduce only")),
    ] {
        assert_eq!(twap(&market, &intent), Err(refused), "{intent:?}");
    }
    let unpriced = wire(twap(&btc(), &TwapIntent::new(Side::Sell, sized("0.123456"), 5)));
    assert!(unpriced.contains(r#""b":false,"s":"0.12345""#), "a size alone is cut to the grid: {unpriced}");
}

/// `details` holds both keys once either is set, and is absent for neither.
#[test]
fn a_twap_may_wait_for_the_mark_and_hold_its_slices_to_a_worst_price() {
    let week = twap(&btc(), &TwapIntent::new(Side::Buy, Amount::Size(dec("0.01")), Twap::MAX_MINUTES)).unwrap();
    let body = r#"{"type":"twapOrder","twap":{"a":0,"b":true,"s":"0.01","r":false,"m":10080,"t":false}"#;
    let (above, below) = (TwapStart::Above(dec("90000")), TwapStart::Below(dec("80000.5")));
    for (order, details) in [
        (week, ""),
        (week.starting(above).unwrap(), r#","details":{"t":{"p":"90000","a":true},"s":null}"#),
        (week.no_worse_than(dec("95000")).unwrap(), r#","details":{"t":null,"s":"95000"}"#),
        (
            week.no_worse_than(dec("95000")).and_then(|held| held.starting(below)).unwrap(),
            r#","details":{"t":{"p":"80000.5","a":false},"s":"95000"}"#,
        ),
    ] {
        assert_eq!(order.wire(), format!("{body}{details}}}"));
    }
    assert_eq!((week.start(), week.starting(below).unwrap().start()), (None, Some(below)));
    assert_eq!(week.no_worse_than(dec("95000")).unwrap().worst_price(), Some(dec("95000")));
    for refused in [week.starting(TwapStart::Above(Dec::ZERO)), week.no_worse_than(Dec::ZERO)] {
        assert_eq!(refused, Err(TradeError::NoPrice(Dec::ZERO)));
    }
}

/// A TWAP and its cancel name the market they act on, as an order does.
#[test]
fn a_twap_and_its_cancel_name_their_asset() {
    let asset = btc().asset();
    let placed = twap(&btc(), &TwapIntent::new(Side::Buy, Amount::Size(dec("0.01")), 30));
    assert_eq!(placed.map(|twap| twap.asset()), Ok(asset));
    assert_eq!(TwapCancel::new(asset, 1234).asset(), asset);
}
