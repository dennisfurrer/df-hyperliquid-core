//! Messages recorded from Dwellir's `MarketStreaming` on mainnet, 2026-12-01, as hex in
//! `fixtures/dwellir/grpc.json`: two BTC books, three BTC tops of book, three BTC trade messages,
//! two BTC fill messages (from `StreamAllFills`, the same `FillsUpdate` as `StreamUserFills`), two
//! liquidation messages with no fills, and ZETA's L4 snapshot and first diff. Then messages written
//! here for the fields the recording did not have.

use super::*;
use crate::grpc::proto::Writer;
use crate::utils::Json;

const RECORDED: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/dwellir/grpc.json"));

fn recorded(method: &str) -> Vec<Vec<u8>> {
    let manifest = Json::parse(RECORDED).unwrap();
    manifest
        .get(method)
        .and_then(|call| call.get("messages"))
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .map(|message| crate::utils::hex::decode(message.as_str().unwrap()).unwrap())
        .collect()
}

fn dec(text: &str) -> Dec {
    Dec::parse(text).unwrap()
}

#[test]
fn books_read_with_twenty_levels_best_first() {
    let books: Vec<L2BookUpdate> = recorded("StreamL2Book").iter().map(|m| L2BookUpdate::decode(m).unwrap()).collect();
    assert_eq!(books.len(), 2);
    for update in &books {
        let book = &update.book;
        assert_eq!(book.coin, "BTC");
        assert_eq!((book.bids.len(), book.asks.len()), (20, 20));
        assert!(book.bids.windows(2).all(|pair| pair[0].px > pair[1].px));
        assert!(book.asks.windows(2).all(|pair| pair[0].px < pair[1].px));
        assert!(book.bids[0].px < book.asks[0].px);
        assert!(book.bids.iter().chain(&book.asks).all(|level| level.n > 0 && level.sz.is_positive()));
        assert_eq!(book.spread, None);
        assert!(book.time > 1_796_000_000_000);
    }
    assert!(books[1].block_number > books[0].block_number);
    assert!(books[1].book.time >= books[0].book.time);
    assert_eq!(books[0].book.bids[0], Level { px: dec("60774"), sz: dec("11.28294"), n: 24 });
}

#[test]
fn tops_of_book_read_as_bbo() {
    let tops: Vec<BboUpdate> = recorded("StreamBbo").iter().map(|m| BboUpdate::decode(m).unwrap()).collect();
    assert_eq!(tops.len(), 3);
    for top in &tops {
        assert_eq!(top.bbo.coin, "BTC");
        let (bid, ask) = (top.bbo.bid.unwrap(), top.bbo.ask.unwrap());
        assert!(bid.px < ask.px);
    }
    assert_eq!(tops[0].bbo.bid, Some(Level { px: dec("60774"), sz: dec("9.98408"), n: 26 }));
    assert!(tops.windows(2).all(|pair| pair[1].block_number > pair[0].block_number));
}

#[test]
fn trades_read_with_every_address() {
    let messages: Vec<TradesUpdate> =
        recorded("StreamTrades").iter().map(|m| TradesUpdate::decode(m).unwrap()).collect();
    assert_eq!(messages.len(), 3);
    let first = &messages[0];
    assert_eq!((first.time, first.block_number), (1_796_152_006_512, 1_241_881_720));
    let record = &first.trades[0];
    assert_eq!(record.trade.coin, "BTC");
    assert_eq!(record.trade.side, Side::Sell);
    assert_eq!((record.trade.px, record.trade.sz), (dec("60771.0"), dec("0.00823")));
    assert_eq!(record.trade.tid, 200_099_417_926_621);
    assert_eq!(record.trade.time, 1_796_152_006_512);
    assert_eq!(record.trade.hash, "0x32c8d9cd3404dfb63442044a059c780206c000b2cf07fe88d691851ff308b9a0");
    assert_eq!(record.trade.buyer, "0xb7bd9cef0e2826d783f2704d578efbaf705c2f3a".parse().unwrap());
    assert_eq!(record.trade.seller, "0x5b55edaf8f5a78d5ca2328c9dc5ff0f292530de6".parse().unwrap());
    assert_eq!((record.bid_users.len(), record.ask_users.len(), record.synthetic), (1, 1, false));
    assert!(messages.iter().flat_map(|m| &m.trades).all(|r| r.trade.buyer == r.bid_users[0]));
}

#[test]
fn fills_read_as_the_account_s_own() {
    let messages: Vec<FillsUpdate> =
        recorded("StreamAllFills").iter().map(|m| FillsUpdate::decode(m).unwrap()).collect();
    let first = &messages[0];
    assert_eq!((first.time, first.block_number, first.sequence), (1_796_152_009_080, 1_241_881_756, 7));
    let maker = &first.fills[0];
    assert_eq!(maker.user, "0xb7bd9cef0e2826d783f2704d578efbaf705c2f3a".parse().unwrap());
    let fill = &maker.fill;
    assert_eq!((fill.coin.as_str(), fill.side, fill.px, fill.sz), ("BTC", Side::Buy, dec("60771.0"), dec("0.00085")));
    assert_eq!(
        (fill.dir.as_str(), fill.start_position, fill.closed_pnl),
        ("Close Short", dec("-2.45358"), dec("0.0051"))
    );
    assert_eq!((fill.fee, fill.fee_token.as_str(), fill.crossed), (dec("-0.000516"), "USDC", false));
    assert_eq!((fill.oid, fill.tid, fill.time), (621_496_618_133, 672_734_956_391_165, 1_796_152_009_080));
    assert_eq!(fill.cloid.as_deref(), Some("0x00000000000000231796120897821271"));
    assert_eq!((fill.twap_id, maker.builder, fill.builder_fee, &fill.liquidation), (None, None, None, &None));
    let taker = &first.fills[1].fill;
    assert_eq!((taker.side, taker.crossed, taker.twap_id), (Side::Sell, true, Some(2_924_091)));
    assert_eq!(taker.hash, format!("0x{}", "0".repeat(64)), "a TWAP slice");
}

#[test]
fn a_block_without_liquidations_reads_with_no_fills() {
    let messages: Vec<FillsUpdate> =
        recorded("StreamLiquidationFills").iter().map(|m| FillsUpdate::decode(m).unwrap()).collect();
    assert_eq!(messages.len(), 2);
    assert!(messages.iter().all(|m| m.fills.is_empty()));
    assert_eq!(messages[1].sequence, messages[0].sequence + 1);
}

#[test]
fn an_l4_snapshot_reads_every_order_and_a_diff_keeps_its_json() {
    let messages = recorded("StreamL4Book");
    let L4BookUpdate::Snapshot(snapshot) = L4BookUpdate::decode(&messages[0]).unwrap() else { panic!("a snapshot") };
    assert_eq!(snapshot.coin, "ZETA");
    assert!(!snapshot.bids.is_empty() && !snapshot.asks.is_empty());
    assert!(snapshot.bids.iter().all(|order| order.side == Side::Buy && order.coin == "ZETA"));
    assert!(snapshot.asks.iter().all(|order| order.side == Side::Sell));
    assert!(snapshot.bids[0].limit_px < snapshot.asks[0].limit_px);
    let first = &snapshot.bids[0];
    assert_eq!(first.user, "0x4e60e3a4a32d63d245aa4e4ce304b4254b088f95".parse().unwrap());
    assert_eq!((first.limit_px, first.sz, first.oid), (dec("0.02843"), dec("14069.6"), 621_497_454_604));
    assert_eq!(
        (first.trigger_condition.as_str(), first.trigger_px, first.order_type.as_str()),
        ("N/A", dec("0.0"), "Limit")
    );
    assert_eq!(
        (first.tif.as_deref(), first.cloid.as_deref()),
        (Some("Alo"), Some("0x5f4e0200000000006c00000000000000"))
    );
    assert!(first.timestamp <= snapshot.time);

    let L4BookUpdate::Diff(diff) = L4BookUpdate::decode(&messages[1]).unwrap() else { panic!("a diff") };
    assert_eq!(diff.block_number, snapshot.block_number + 1);
    let json = Json::parse(&diff.json).unwrap();
    assert!(json.get("order_statuses").and_then(Json::as_array).is_some());
    assert!(json.get("book_diffs").and_then(Json::as_array).is_some());
}

/// A fill with a builder and a liquidation, and a trade with two makers, written here.
#[test]
fn builder_liquidation_and_several_makers_read() {
    let mut builder = Writer::new();
    builder.string(1, "0x1111111111111111111111111111111111111111").string(2, "0.01");
    let mut liquidation = Writer::new();
    liquidation.string(1, "0x2222222222222222222222222222222222222222").string(2, "60010.5").string(3, "market");
    let mut fill = Writer::new();
    fill.string(1, "0x3333333333333333333333333333333333333333").string(2, "BTC").string(3, "60000").string(4, "0.5");
    fill.string(5, "A").uint(6, 1).uint(42, 9).bytes(16, builder.as_bytes()).bytes(19, liquidation.as_bytes());
    let mut update = Writer::new();
    update.uint(3, 12).bytes(4, fill.as_bytes());
    let read = FillsUpdate::decode(update.as_bytes()).unwrap();
    let record = &read.fills[0];
    assert_eq!(record.builder, Some("0x1111111111111111111111111111111111111111".parse().unwrap()));
    assert_eq!(record.fill.builder_fee, Some(dec("0.01")));
    let liquidated = record.fill.liquidation.as_ref().unwrap();
    assert_eq!(liquidated.liquidated_user, Some("0x2222222222222222222222222222222222222222".parse().unwrap()));
    assert_eq!((liquidated.mark_px, liquidated.method.as_str()), (dec("60010.5"), "market"));
    assert_eq!((record.fill.fee, record.fill.closed_pnl), (Dec::default(), Dec::default()), "not sent reads as zero");

    let mut trade = Writer::new();
    trade.string(1, "#14730").string(2, "B").string(3, "0.42").string(4, "10").uint(10, 1);
    for maker in ["0x4444444444444444444444444444444444444444", "0x5555555555555555555555555555555555555555"] {
        trade.string(9, maker);
    }
    trade.string(8, "0x6666666666666666666666666666666666666666");
    let mut update = Writer::new();
    update.bytes(3, trade.as_bytes());
    let record = &TradesUpdate::decode(update.as_bytes()).unwrap().trades[0];
    assert_eq!(record.ask_users.len(), 2);
    assert_eq!(record.trade.seller, record.ask_users[0]);
    assert!(record.synthetic);
}

#[test]
fn a_message_that_does_not_read_says_which_and_why() {
    let error = L2BookUpdate::decode(&[0x22, 0x05, 0x0a]).unwrap_err();
    assert_eq!(error.message, "L2BookUpdate");
    let mut level = Writer::new();
    level.string(1, "1.5e3").string(2, "1");
    let mut book = Writer::new();
    book.bytes(4, level.as_bytes());
    let error = L2BookUpdate::decode(book.as_bytes()).unwrap_err();
    assert_eq!(error.message, "L2Level");
    assert!(error.why.contains("px `1.5e3`"), "{error}");
    let mut trade = Writer::new();
    trade.string(2, "X").string(3, "1").string(4, "1");
    let mut update = Writer::new();
    update.bytes(3, trade.as_bytes());
    assert!(TradesUpdate::decode(update.as_bytes()).unwrap_err().why.contains("side"));
    assert_eq!(L4BookUpdate::decode(&[]).unwrap_err().why, "no snapshot or diff");
    let mut fill = Writer::new();
    fill.string(3, "1").string(4, "1").string(5, "B");
    let mut update = Writer::new();
    update.bytes(4, fill.as_bytes());
    assert_eq!(FillsUpdate::decode(update.as_bytes()).unwrap_err().why, "no user");
}
