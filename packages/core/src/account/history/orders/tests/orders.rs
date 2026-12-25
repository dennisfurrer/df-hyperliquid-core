//! The order rows as the venue writes them. Live answers, mainnet, 2026-10-08, trimmed to a few whole
//! rows each: one account's resting orders, and another's order history, one row of each status,
//! order type and time in force; and a third's TWAP history, 2026-10-21, cut to its newest four
//! rows. The reads, and the statuses by either id, run in the mocked journeys.

use crate::utils::Dec;

use super::*;
use crate::trade::orders::{Side, Tif, Tpsl, TwapStart};

const OPEN: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/trade/open_orders.json"));
const FRONTEND: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/trade/frontend_open_orders.json"));
const HISTORY: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/trade/historical_orders.json"));
const TWAPS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/trade/twap_history_mainnet.json"));
/// Five rows of one account's, 2026-12-24.
const BOUNDED: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/trade/twap_history_bounded_mainnet.json"));

fn dec(text: &str) -> Dec {
    Dec::parse(text).unwrap()
}

/// Every recorded resting order, read or sent, carries its original size: a row without it is
/// refused, not read as a size unknown.
#[test]
fn an_open_order_reads_reduce_only_where_written_and_needs_its_original_size() {
    let orders: Vec<OpenOrder> = serde_json::from_str(OPEN).unwrap();
    assert_eq!(orders.len(), 3);
    let stop = &orders[0];
    assert_eq!((stop.coin.as_str(), stop.side, stop.oid), ("ENS", Side::Buy, 569_021_780_586));
    assert_eq!((stop.limit_px, stop.sz, stop.orig_sz), (dec("6.5232"), Dec::ZERO, Dec::ZERO));
    assert!(stop.reduce_only);
    assert_eq!(stop.cloid, Some("0xba5ed11067f2cc01ba5ed10000ba5ed1".parse().unwrap()));
    let spot = &orders[1];
    assert_eq!((spot.coin.as_str(), spot.limit_px, spot.sz), ("@142", dec("79335"), dec("0.00126")));
    assert!(!spot.reduce_only, "absent is false");
    assert_eq!(orders[2].side, Side::Sell, "A is a sell");
    let mut row: serde_json::Value = serde_json::from_str::<Vec<serde_json::Value>>(OPEN).unwrap().remove(1);
    row.as_object_mut().unwrap().remove("origSz");
    assert!(serde_json::from_value::<OpenOrder>(row).is_err());
}

/// A kind is read from the venue's words, and a word this build does not know is kept as written.
#[test]
fn a_frontend_order_says_what_kind_of_order_it_is_in_the_venue_s_words() {
    for (word, kind, tpsl, at_market) in [
        ("Limit", OrderKind::Limit, None, false),
        ("Market", OrderKind::Market, None, true),
        ("Stop Market", OrderKind::StopMarket, Some(Tpsl::StopLoss), true),
        ("Stop Limit", OrderKind::StopLimit, Some(Tpsl::StopLoss), false),
        ("Take Profit Market", OrderKind::TakeProfitMarket, Some(Tpsl::TakeProfit), true),
        ("Take Profit Limit", OrderKind::TakeProfitLimit, Some(Tpsl::TakeProfit), false),
        ("Liquidation Market", OrderKind::Other("Liquidation Market".to_owned()), None, false),
        ("stop market", OrderKind::Other("stop market".to_owned()), None, false),
    ] {
        assert_eq!(OrderKind::parse(word), kind, "{word}");
        assert_eq!((kind.word(), kind.tpsl(), kind.fills_at_market()), (word, tpsl, at_market), "{word}");
    }
    let orders: Vec<FrontendOrder> = serde_json::from_str(FRONTEND).unwrap();
    let stop = &orders[0];
    assert_eq!(
        (stop.order_type.clone(), stop.trigger(), stop.tpsl()),
        (OrderKind::StopMarket, Some(dec("6.04")), Some(Tpsl::StopLoss))
    );
    assert_eq!(
        (stop.trigger_condition.as_str(), stop.tif.as_deref(), stop.time_in_force(), stop.is_position_tpsl),
        ("Price above 6.04", None, None, true)
    );
    let limit = &orders[1];
    assert_eq!((limit.order_type.clone(), limit.trigger(), limit.tpsl()), (OrderKind::Limit, None, None));
    assert_eq!((limit.time_in_force(), limit.orig_sz), (Some(Tif::Gtc), dec("0.00126")));
    assert!(limit.children.is_empty());
    let take = &orders[2];
    assert_eq!((take.side, take.trigger()), (Side::Sell, Some(dec("0.009572"))));
}

#[test]
fn every_status_reads_as_its_kind_of_end_and_an_unread_lookup_is_refused() {
    let history: Vec<OrderRecord> = serde_json::from_str(HISTORY).unwrap();
    let states: Vec<OrderState> = history.iter().map(|record| record.status.clone()).collect();
    for (state, word) in [
        (OrderState::Filled, "filled"),
        (OrderState::Open, "open"),
        (OrderState::Triggered, "triggered"),
        (OrderState::Canceled("canceled".to_owned()), "canceled"),
        (OrderState::Canceled("reduceOnlyCanceled".to_owned()), "reduceOnlyCanceled"),
        (OrderState::Canceled("siblingFilledCanceled".to_owned()), "siblingFilledCanceled"),
        (OrderState::Rejected("reduceOnlyRejected".to_owned()), "reduceOnlyRejected"),
        (OrderState::Rejected("minTradeNtlRejected".to_owned()), "minTradeNtlRejected"),
    ] {
        assert!(states.contains(&state), "{word}");
        assert_eq!(state.word(), word);
    }
    for (word, state) in [
        ("scheduledCancel", OrderState::Canceled("scheduledCancel".to_owned())),
        ("internalCancel", OrderState::Canceled("internalCancel".to_owned())),
        ("rejected", OrderState::Rejected("rejected".to_owned())),
        ("new", OrderState::Other("new".to_owned())),
    ] {
        assert_eq!(serde_json::from_str::<OrderState>(&format!("\"{word}\"")).unwrap(), state, "{word}");
    }
    let unread = serde_json::from_str::<OrderLookup>(r#"{"status":"somethingElse"}"#).unwrap_err();
    assert!(unread.to_string().contains("orderStatus answered `somethingElse`"), "{unread}");
}

/// Two TWAPs, newest first, each stopped after it started. A row's `time` is in seconds and its
/// TWAP's `timestamp` in milliseconds: the start is the second its TWAP was placed.
#[test]
fn a_twap_history_keeps_a_row_for_each_change_of_state_newest_first() {
    let rows: Vec<TwapEvent> = serde_json::from_str(TWAPS).unwrap();
    let ids: Vec<(Option<u64>, &str)> = rows.iter().map(|row| (row.twap_id, row.status.status.as_str())).collect();
    assert_eq!(
        ids,
        [
            (Some(2_305_816), "terminated"),
            (Some(2_305_816), "activated"),
            (Some(2_281_204), "terminated"),
            (Some(2_281_204), "activated"),
        ]
    );
    assert!(rows.windows(2).all(|pair| pair[0].time >= pair[1].time), "newest first");
    let (stopped, started) = (&rows[0], &rows[1]);
    assert_eq!((stopped.state.coin.as_str(), stopped.state.side, stopped.state.minutes), ("BTC", Side::Buy, 10_080));
    assert_eq!(
        (stopped.state.sz, stopped.state.executed_sz, stopped.state.executed_ntl),
        (dec("1.14828"), dec("0.0051"), dec("424.3892"))
    );
    assert_eq!((started.state.executed_sz, started.status.description.as_deref()), (Dec::ZERO, None));
    assert_eq!((started.time, started.state.timestamp), (1_791_731_384, 1_791_731_384_499));
    assert_eq!(started.time, started.state.timestamp / 1000);
    assert_eq!(stopped.state.user, "0x8d1548a936241928cef288a1c377919a5d511f7a".parse::<Address>().unwrap());
}

/// A sell that waits for 252 and takes no less than 251 says so until it starts, and keeps its bound after.
/// One held to 260 finished after its seven days with 3.75 of 200 sold: a slice the bound allows no fill for
/// is not made up at a worse price. In October the venue still ended one that passed its bound.
#[test]
fn a_twap_with_a_trigger_and_a_worst_price_reads_with_both() {
    let rows: Vec<TwapEvent> = serde_json::from_str(BOUNDED).unwrap();
    let read: Vec<_> =
        rows.iter().map(|row| (row.status.status.as_str(), row.state.trigger, row.state.stop_px)).collect();
    assert_eq!(
        read,
        [
            ("finished", None, Some(dec("260"))),
            ("activated", None, Some(dec("251"))),
            ("waitingForTrigger", Some(TwapStart::Above(dec("252"))), Some(dec("251"))),
            ("error", None, Some(dec("65"))),
            ("stopped", None, Some(dec("218"))),
        ]
    );
    assert_eq!((rows[0].state.executed_sz, rows[0].state.sz), (dec("3.75"), dec("200")));
    assert!(rows[1].state.timestamp > rows[2].state.timestamp, "its time starts once it runs");
    assert_eq!(rows[3].status.description.as_deref(), Some("Insufficient margin to place order."));
    let below = BOUNDED.replace(r#""above":true"#, r#""above":false"#);
    let rows: Vec<TwapEvent> = serde_json::from_str(&below).unwrap();
    assert_eq!(rows[2].state.trigger, Some(TwapStart::Below(dec("252"))));
}
