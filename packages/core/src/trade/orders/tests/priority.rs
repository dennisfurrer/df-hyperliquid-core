//! A priority rate: a share of the notional in hundred-millionths, posted where the grouping goes,
//! on the orders the docs' priority fees page allows.

use super::*;
use crate::trade::builder::{Builder, BuilderFee};
use crate::trade::orders::{Grouping, PlaceOrder, Side, Tpsl};
use crate::utils::Asset;
use crate::utils::sign::L1Action;

const BUILDER: &str = "0x6967d7acd1ec5f210e9590666498e0cc5d13a843";

fn dec(text: &str) -> Dec {
    text.parse().unwrap()
}

fn resting(asset: u32, tif: Tif) -> Order {
    Order::limit(Asset::from_id(asset), Side::Buy, dec("80000"), dec("0.001"), tif)
}

#[test]
fn a_rate_is_counted_in_hundred_millionths_and_reads_in_basis_points() {
    for (bps, units) in [("8", 80_000), ("2.5", 25_000), ("0.0001", 1), ("10000", 100_000_000)] {
        let rate = PriorityRate::from_basis_points(dec(bps)).unwrap();
        assert_eq!((rate.units(), PriorityRate::from_units(units)), (units, Some(rate)), "{bps}");
        assert_eq!(rate.to_string(), format!("{bps} bps"));
    }
    assert_eq!(PriorityRate::from_basis_points(dec("8")), Some(PriorityRate::FASTEST_IOC));
    for bps in ["0", "-1", "0.00001", "10000.0001"] {
        assert_eq!(PriorityRate::from_basis_points(dec(bps)), None, "{bps}");
    }
    assert_eq!((PriorityRate::from_units(0), PriorityRate::from_units(100_000_001)), (None, None));
}

#[test]
fn a_rate_is_posted_in_place_of_the_grouping_and_before_the_builder() {
    let rate = PriorityRate::from_units(12_345).unwrap();
    let builder = Builder::new(BUILDER.parse().unwrap(), BuilderFee::from_tenths(10));
    let paid = PlaceOrder::one(resting(0, Tif::Alo)).through(builder).prioritized(rate).unwrap();
    assert_eq!(paid.priority(), Some(rate));
    assert!(
        paid.wire().ends_with(&format!(r#""grouping":{{"p":12345}},"builder":{{"b":"{BUILDER}","f":10}}}}"#)),
        "{}",
        paid.wire()
    );
    let grouped = paid.grouped(Grouping::NormalTpsl);
    assert_eq!(grouped.priority(), None, "one key holds the grouping or the rate");
    assert!(grouped.wire().contains(r#""grouping":"normalTpsl""#), "{}", grouped.wire());
}

#[test]
fn a_rate_goes_on_iocs_or_on_post_only_orders_that_may_open_and_on_no_outcome() {
    let (ioc, alo) = (resting(0, Tif::Ioc), resting(110_001, Tif::Alo));
    let stop = Order::trigger(ioc.asset(), Side::Sell, dec("1"), dec("1"), dec("1"), Tpsl::StopLoss, true);
    for (orders, answer) in [
        (vec![ioc, ioc.reduce_only()], Ok(())),
        (vec![alo, resting(10_107, Tif::Alo)], Ok(())),
        (vec![ioc, alo], Err(BadPriority::Orders)),
        (vec![alo.reduce_only()], Err(BadPriority::Orders)),
        (vec![resting(0, Tif::Gtc)], Err(BadPriority::Orders)),
        (vec![resting(0, Tif::FrontendMarket)], Err(BadPriority::Orders)),
        (vec![stop], Err(BadPriority::Orders)),
        (vec![ioc, resting(100_014_730, Tif::Ioc)], Err(BadPriority::Outcome)),
    ] {
        let paid = PlaceOrder::new(orders.clone()).prioritized(PriorityRate::FASTEST_IOC);
        assert_eq!(paid.map(|_| ()), answer, "{orders:?}");
    }
    let grouped = PlaceOrder::one(ioc).grouped(Grouping::PositionTpsl).prioritized(PriorityRate::FASTEST_IOC);
    assert_eq!(grouped, Err(BadPriority::Grouped));
}
