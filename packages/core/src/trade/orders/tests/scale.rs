//! A scale: resting limits evenly spaced from one price to another, the size split between them to
//! the last lot, the last level the far price itself; `Gtc` or `Alo` only, 2 to 50 levels.

use super::*;
use crate::trade::orders::scale;
use crate::trade::ticket_support::*;
use crate::trade::*;

#[test]
fn a_scale_splits_the_size_across_evenly_spaced_levels() {
    let leg = |price: &str| {
        format!(r#"{{"a":0,"b":true,"p":"{price}","s":"0.001","r":false,"t":{{"limit":{{"tif":"Gtc"}}}}}}"#)
    };
    let ladder = Scale::new(Side::Buy, dec("0.003"), dec("83000"), dec("82000"), 3, Tif::Gtc);
    assert_eq!(
        wire(scale(&btc(), &ladder, None)),
        format!(r#"{{"type":"order","orders":[{},{},{}],"grouping":"na"}}"#, leg("83000"), leg("82500"), leg("82000"))
    );
    let reducing = Scale { reduce_only: true, ..ladder };
    assert!(scale(&btc(), &reducing, None).unwrap().orders().iter().all(Order::is_reduce_only));
    for (market, intent, refused) in [
        (btc(), Scale { tif: Tif::Ioc, ..ladder }, Refusal::ScaleTif(Tif::Ioc)),
        (btc(), Scale { levels: 1, ..ladder }, Refusal::Levels(1)),
        (btc(), Scale { levels: 51, ..ladder }, Refusal::Levels(51)),
        (
            btc(),
            Scale { size: dec("0.0003"), ..ladder },
            Refusal::UnderMinimum { size: dec("0.0001"), price: dec("83000"), minimum: dec("10") },
        ),
        (hype(), reducing, Refusal::Spot("reduce only")),
    ] {
        assert_eq!(scale(&market, &intent, None), Err(refused), "{intent:?}");
    }
}

/// Every lot of the size is sent: what does not divide goes to the first levels.
#[test]
fn a_scale_s_orders_add_up_to_its_size() {
    for (size, levels, sizes) in [
        ("0.0037", 3, vec!["0.00124", "0.00123", "0.00123"]),
        ("0.00300999", 3, vec!["0.001"; 3]),
        ("0.0035", 3, vec!["0.00117", "0.00117", "0.00116"]),
        ("0.006", 4, vec!["0.0015"; 4]),
    ] {
        let ladder = Scale::new(Side::Sell, dec(size), dec("82000"), dec("83000"), levels, Tif::Alo);
        let placed = scale(&btc(), &ladder, None).unwrap();
        let sent: Vec<Dec> = placed.orders().iter().map(Order::size).collect();
        assert_eq!(sent, sizes.iter().map(|size| dec(size)).collect::<Vec<_>>(), "{size} over {levels}");
        assert_eq!(Dec::checked_sum(sent), btc().grid().size(dec(size)), "{size}: all of it, cut to the lot");
    }
}
