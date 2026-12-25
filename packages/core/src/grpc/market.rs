//! The messages of Dwellir's `MarketStreaming` calls, read into this crate's types: a book is a
//! [`Book`], a top of book a [`Bbo`], a trade a [`Trade`], a fill a [`Fill`], each with what the
//! gRPC message adds (the block number, every address on a trade, the fill's own account). Prices
//! and sizes are exact [`Dec`] values read from the message's decimal strings; times are Unix
//! milliseconds. Field numbers are those of Dwellir's `hyperliquid_l1_gateway.v3` proto. Fields
//! this crate does not know are skipped, so a newer server's messages still read.

use crate::account::history::{Fill, FillLiquidation};
use crate::grpc::error::BadMessage;
use crate::grpc::proto::{Field, Reader};
use crate::live::Bbo;
use crate::markets::{Book, Level, Side, Trade};
use crate::utils::{Address, Dec};

/// A message type a call's messages read as.
pub trait Message: Sized {
    /// The message's name in the proto, for errors.
    const NAME: &'static str;

    /// Reads one message's protobuf bytes.
    fn decode(bytes: &[u8]) -> Result<Self, BadMessage>;
}

/// `L2BookUpdate`, from [`crate::grpc::Call::l2_book`]: one coin's whole book at a block, up to
/// the levels asked for (20 a side by default), best first.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct L2BookUpdate {
    /// The book. `time` is the block's time; `spread` is always `None`.
    pub book: Book,
    /// The block the book is at. On a healthy stream it may skip blocks.
    pub block_number: u64,
}

impl Message for L2BookUpdate {
    const NAME: &'static str = "L2BookUpdate";

    /// coin 1, time 2, block_number 3, bids 4, asks 5.
    fn decode(bytes: &[u8]) -> Result<Self, BadMessage> {
        let mut book =
            Book { coin: String::new(), time: 0, bids: Vec::new(), asks: Vec::new(), spread: None, fast: false };
        let mut block_number = 0;
        each(Self::NAME, bytes, |field| {
            match field {
                Field::Bytes(1, coin) => book.coin = text(Self::NAME, "coin", coin)?,
                Field::Varint(2, time) => book.time = time,
                Field::Varint(3, block) => block_number = block,
                Field::Bytes(4, level) => book.bids.push(read_level(level)?),
                Field::Bytes(5, level) => book.asks.push(read_level(level)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(L2BookUpdate { book, block_number })
    }
}

/// `L2Level`: px 1, sz 2, n 3.
fn read_level(bytes: &[u8]) -> Result<Level, BadMessage> {
    const NAME: &str = "L2Level";
    let (mut px, mut sz, mut n) = (None, None, 0u32);
    each(NAME, bytes, |field| {
        match field {
            Field::Bytes(1, value) => px = Some(dec(NAME, "px", value)?),
            Field::Bytes(2, value) => sz = Some(dec(NAME, "sz", value)?),
            Field::Varint(3, count) => {
                n = u32::try_from(count).map_err(|_| BadMessage::new(NAME, "n out of range"))?;
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(Level { px: required(NAME, "px", px)?, sz: required(NAME, "sz", sz)?, n })
}

/// `BboUpdate`, from [`crate::grpc::Call::bbo`]: one coin's best bid and offer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct BboUpdate {
    /// The best bid and offer; a side is `None` when nothing rests on it. `time` is the block's
    /// time.
    pub bbo: Bbo,
    /// The block it is at.
    pub block_number: u64,
}

impl Message for BboUpdate {
    const NAME: &'static str = "BboUpdate";

    /// coin 1, time 2, block_number 3, bid 4, ask 5.
    fn decode(bytes: &[u8]) -> Result<Self, BadMessage> {
        let mut bbo = Bbo { coin: String::new(), time: 0, bid: None, ask: None };
        let mut block_number = 0;
        each(Self::NAME, bytes, |field| {
            match field {
                Field::Bytes(1, coin) => bbo.coin = text(Self::NAME, "coin", coin)?,
                Field::Varint(2, time) => bbo.time = time,
                Field::Varint(3, block) => block_number = block,
                Field::Bytes(4, level) => bbo.bid = Some(read_level(level)?),
                Field::Bytes(5, level) => bbo.ask = Some(read_level(level)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(BboUpdate { bbo, block_number })
    }
}

/// `TradesUpdate`, from [`crate::grpc::Call::trades`]: one block's trades in one coin.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TradesUpdate {
    /// The block's time.
    pub time: u64,
    /// The block.
    pub block_number: u64,
    /// The trades, in the order sent.
    pub trades: Vec<TradeRecord>,
}

/// One trade of a [`TradesUpdate`]: the trade as the venue's `trades` channel gives it, and every
/// address on each side.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TradeRecord {
    /// The trade. `buyer` is the first of `bid_users` and `seller` the first of `ask_users`; the
    /// zero address where a list is empty.
    pub trade: Trade,
    /// Every bid-side address: more than one when one order filled against several.
    pub bid_users: Vec<Address>,
    /// Every ask-side address.
    pub ask_users: Vec<Address>,
    /// True only for a record Dwellir made for the other side of a HIP-4 outcome.
    pub synthetic: bool,
}

impl Message for TradesUpdate {
    const NAME: &'static str = "TradesUpdate";

    /// time 1, block_number 2, trades 3.
    fn decode(bytes: &[u8]) -> Result<Self, BadMessage> {
        let mut update = TradesUpdate { time: 0, block_number: 0, trades: Vec::new() };
        each(Self::NAME, bytes, |field| {
            match field {
                Field::Varint(1, time) => update.time = time,
                Field::Varint(2, block) => update.block_number = block,
                Field::Bytes(3, trade) => update.trades.push(read_trade(trade)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(update)
    }
}

/// `Trade`: coin 1, side 2, px 3, sz 4, hash 5, time 6, tid 7, bid_users 8, ask_users 9,
/// synthetic 10.
fn read_trade(bytes: &[u8]) -> Result<TradeRecord, BadMessage> {
    const NAME: &str = "Trade";
    let (mut coin, mut side, mut px, mut sz, mut hash) = (String::new(), None, None, None, String::new());
    let (mut time, mut tid, mut synthetic) = (0, 0, false);
    let (mut bid_users, mut ask_users) = (Vec::new(), Vec::new());
    each(NAME, bytes, |field| {
        match field {
            Field::Bytes(1, value) => coin = text(NAME, "coin", value)?,
            Field::Bytes(2, value) => side = Some(read_side(NAME, value)?),
            Field::Bytes(3, value) => px = Some(dec(NAME, "px", value)?),
            Field::Bytes(4, value) => sz = Some(dec(NAME, "sz", value)?),
            Field::Bytes(5, value) => hash = text(NAME, "hash", value)?,
            Field::Varint(6, value) => time = value,
            Field::Varint(7, value) => tid = value,
            Field::Bytes(8, value) => bid_users.push(address(NAME, "bid_users", value)?),
            Field::Bytes(9, value) => ask_users.push(address(NAME, "ask_users", value)?),
            Field::Varint(10, value) => synthetic = value != 0,
            _ => {}
        }
        Ok(())
    })?;
    let none = Address::from_bytes([0; 20]);
    let trade = Trade {
        coin,
        side: required(NAME, "side", side)?,
        px: required(NAME, "px", px)?,
        sz: required(NAME, "sz", sz)?,
        time,
        hash,
        tid,
        buyer: bid_users.first().copied().unwrap_or(none),
        seller: ask_users.first().copied().unwrap_or(none),
    };
    Ok(TradeRecord { trade, bid_users, ask_users, synthetic })
}

/// `FillsUpdate`, from [`crate::grpc::Call::user_fills`] and
/// [`crate::grpc::Call::liquidation_fills`]: one block's fills.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FillsUpdate {
    /// The block's time.
    pub time: u64,
    /// The block.
    pub block_number: u64,
    /// Counts the call's messages from 1. A gap means messages were lost: resubscribe. A message
    /// whose fills were all filtered out is still sent, with no fills, so the count has no gaps.
    pub sequence: u64,
    /// The fills, in the order sent.
    pub fills: Vec<FillRecord>,
}

/// One fill of a [`FillsUpdate`]: the account it belongs to, the fill as `userFills` gives it, and
/// the builder that routed it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FillRecord {
    /// The account the fill belongs to.
    pub user: Address,
    /// The fill. `builder_fee` is the builder's fee where a builder routed it.
    pub fill: Fill,
    /// The builder's address, where a builder routed the order.
    pub builder: Option<Address>,
}

impl Message for FillsUpdate {
    const NAME: &'static str = "FillsUpdate";

    /// time 1, block_number 2, sequence 3, fills 4.
    fn decode(bytes: &[u8]) -> Result<Self, BadMessage> {
        let mut update = FillsUpdate { time: 0, block_number: 0, sequence: 0, fills: Vec::new() };
        each(Self::NAME, bytes, |field| {
            match field {
                Field::Varint(1, time) => update.time = time,
                Field::Varint(2, block) => update.block_number = block,
                Field::Varint(3, sequence) => update.sequence = sequence,
                Field::Bytes(4, fill) => update.fills.push(read_fill(fill)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(update)
    }
}

/// `Fill`: user 1, coin 2, px 3, sz 4, side 5, time 6, hash 7, tid 8, crossed 9, dir 10,
/// start_position 11, oid 12, closed_pnl 13, fee 14, fee_token 15, builder 16, cloid 17,
/// twap_id 18, liquidation 19. A decimal that is not sent reads as zero.
fn read_fill(bytes: &[u8]) -> Result<FillRecord, BadMessage> {
    const NAME: &str = "Fill";
    let mut user = None;
    let mut builder = None;
    let mut fill = Fill {
        coin: String::new(),
        px: Dec::default(),
        sz: Dec::default(),
        side: Side::Buy,
        time: 0,
        start_position: Dec::default(),
        dir: String::new(),
        closed_pnl: Dec::default(),
        hash: String::new(),
        oid: 0,
        crossed: false,
        fee: Dec::default(),
        tid: 0,
        cloid: None,
        fee_token: String::new(),
        builder_fee: None,
        liquidation: None,
        twap_id: None,
    };
    let (mut px, mut sz, mut side) = (None, None, None);
    each(NAME, bytes, |field| {
        match field {
            Field::Bytes(1, value) => user = Some(address(NAME, "user", value)?),
            Field::Bytes(2, value) => fill.coin = text(NAME, "coin", value)?,
            Field::Bytes(3, value) => px = Some(dec(NAME, "px", value)?),
            Field::Bytes(4, value) => sz = Some(dec(NAME, "sz", value)?),
            Field::Bytes(5, value) => side = Some(read_side(NAME, value)?),
            Field::Varint(6, value) => fill.time = value,
            Field::Bytes(7, value) => fill.hash = text(NAME, "hash", value)?,
            Field::Varint(8, value) => fill.tid = value,
            Field::Varint(9, value) => fill.crossed = value != 0,
            Field::Bytes(10, value) => fill.dir = text(NAME, "dir", value)?,
            Field::Bytes(11, value) => fill.start_position = dec(NAME, "start_position", value)?,
            Field::Varint(12, value) => fill.oid = value,
            Field::Bytes(13, value) => fill.closed_pnl = dec(NAME, "closed_pnl", value)?,
            Field::Bytes(14, value) => fill.fee = dec(NAME, "fee", value)?,
            Field::Bytes(15, value) => fill.fee_token = text(NAME, "fee_token", value)?,
            Field::Bytes(16, value) => {
                let (address, fee) = read_builder(value)?;
                builder = address;
                fill.builder_fee = fee;
            }
            Field::Bytes(17, value) => fill.cloid = Some(text(NAME, "cloid", value)?),
            Field::Varint(18, value) => fill.twap_id = Some(value),
            Field::Bytes(19, value) => fill.liquidation = Some(read_liquidation(value)?),
            _ => {}
        }
        Ok(())
    })?;
    fill.px = required(NAME, "px", px)?;
    fill.sz = required(NAME, "sz", sz)?;
    fill.side = required(NAME, "side", side)?;
    Ok(FillRecord { user: required(NAME, "user", user)?, fill, builder })
}

/// `FillBuilder`: address 1, fee 2.
fn read_builder(bytes: &[u8]) -> Result<(Option<Address>, Option<Dec>), BadMessage> {
    const NAME: &str = "FillBuilder";
    let (mut builder, mut fee) = (None, None);
    each(NAME, bytes, |field| {
        match field {
            Field::Bytes(1, value) if !value.is_empty() => builder = Some(address(NAME, "address", value)?),
            Field::Bytes(2, value) if !value.is_empty() => fee = Some(dec(NAME, "fee", value)?),
            _ => {}
        }
        Ok(())
    })?;
    Ok((builder, fee))
}

/// `FillLiquidation`: liquidated_user 1, mark_px 2, method 3.
fn read_liquidation(bytes: &[u8]) -> Result<FillLiquidation, BadMessage> {
    const NAME: &str = "FillLiquidation";
    let mut liquidation = FillLiquidation { liquidated_user: None, mark_px: Dec::default(), method: String::new() };
    each(NAME, bytes, |field| {
        match field {
            Field::Bytes(1, value) if !value.is_empty() => {
                liquidation.liquidated_user = Some(address(NAME, "liquidated_user", value)?);
            }
            Field::Bytes(2, value) => liquidation.mark_px = dec(NAME, "mark_px", value)?,
            Field::Bytes(3, value) => liquidation.method = text(NAME, "method", value)?,
            _ => {}
        }
        Ok(())
    })?;
    Ok(liquidation)
}

/// `L4BookUpdate`, from [`crate::grpc::Call::l4_book`]: the whole book with every order's owner,
/// or one block's changes to it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum L4BookUpdate {
    /// The whole book: first on the stream, and again later when the book is reset. It replaces
    /// whatever was held.
    Snapshot(L4Snapshot),
    /// One block's changes, kept as the JSON the node writes.
    Diff(L4Diff),
}

/// `L4BookSnapshot`: every resting order of one coin at a block, each side in book order.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct L4Snapshot {
    /// The coin.
    pub coin: String,
    /// The block's time.
    pub time: u64,
    /// The block.
    pub block_number: u64,
    /// The resting buy orders.
    pub bids: Vec<L4Order>,
    /// The resting sell orders.
    pub asks: Vec<L4Order>,
}

/// `L4Order`: one resting order and its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct L4Order {
    /// The account that placed it.
    pub user: Address,
    /// The coin.
    pub coin: String,
    /// The side it rests on.
    pub side: Side,
    /// The limit price.
    pub limit_px: Dec,
    /// The size resting.
    pub sz: Dec,
    /// The order id.
    pub oid: u64,
    /// When the order was placed, not the snapshot's time.
    pub timestamp: u64,
    /// As the venue writes it, such as `N/A`.
    pub trigger_condition: String,
    /// Whether it is a trigger order.
    pub is_trigger: bool,
    /// The trigger price; zero when it is not a trigger order.
    pub trigger_px: Dec,
    /// Whether it is a TP/SL on the whole position.
    pub is_position_tpsl: bool,
    /// Whether it may only reduce a position.
    pub reduce_only: bool,
    /// As the venue writes it, such as `Limit`.
    pub order_type: String,
    /// `Gtc`, `Alo` or `Ioc`, when sent.
    pub tif: Option<String>,
    /// The client order id, when it has one.
    pub cloid: Option<String>,
    /// True only for an order Dwellir made to mirror the other side of a HIP-4 outcome.
    pub synthetic: bool,
}

/// `L4BookDiff`: one block's changes to the book.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct L4Diff {
    /// The block's time.
    pub time: u64,
    /// The block.
    pub block_number: u64,
    /// The changes as the node writes them: a JSON object with `order_statuses` and
    /// `book_diffs`, the same text Dwellir's websocket sends in an `l4Book` update.
    pub json: String,
}

impl Message for L4BookUpdate {
    const NAME: &'static str = "L4BookUpdate";

    /// snapshot 1 or diff 2.
    fn decode(bytes: &[u8]) -> Result<Self, BadMessage> {
        let mut update = None;
        each(Self::NAME, bytes, |field| {
            match field {
                Field::Bytes(1, snapshot) => update = Some(L4BookUpdate::Snapshot(read_snapshot(snapshot)?)),
                Field::Bytes(2, diff) => update = Some(L4BookUpdate::Diff(read_diff(diff)?)),
                _ => {}
            }
            Ok(())
        })?;
        required(Self::NAME, "snapshot or diff", update)
    }
}

/// `L4BookSnapshot`: coin 1, time 2, block_number 3, bids 4, asks 5.
fn read_snapshot(bytes: &[u8]) -> Result<L4Snapshot, BadMessage> {
    const NAME: &str = "L4BookSnapshot";
    let mut snapshot = L4Snapshot { coin: String::new(), time: 0, block_number: 0, bids: Vec::new(), asks: Vec::new() };
    each(NAME, bytes, |field| {
        match field {
            Field::Bytes(1, value) => snapshot.coin = text(NAME, "coin", value)?,
            Field::Varint(2, value) => snapshot.time = value,
            Field::Varint(3, value) => snapshot.block_number = value,
            Field::Bytes(4, value) => snapshot.bids.push(read_order(value)?),
            Field::Bytes(5, value) => snapshot.asks.push(read_order(value)?),
            _ => {}
        }
        Ok(())
    })?;
    Ok(snapshot)
}

/// `L4Order`: user 1, coin 2, side 3, limit_px 4, sz 5, oid 6, timestamp 7, trigger_condition 8,
/// is_trigger 9, trigger_px 10, is_position_tpsl 11, reduce_only 12, order_type 13, tif 14,
/// cloid 15, synthetic 16.
fn read_order(bytes: &[u8]) -> Result<L4Order, BadMessage> {
    const NAME: &str = "L4Order";
    let (mut user, mut side, mut limit_px, mut sz) = (None, None, None, None);
    let mut order = L4Order {
        user: Address::from_bytes([0; 20]),
        coin: String::new(),
        side: Side::Buy,
        limit_px: Dec::default(),
        sz: Dec::default(),
        oid: 0,
        timestamp: 0,
        trigger_condition: String::new(),
        is_trigger: false,
        trigger_px: Dec::default(),
        is_position_tpsl: false,
        reduce_only: false,
        order_type: String::new(),
        tif: None,
        cloid: None,
        synthetic: false,
    };
    each(NAME, bytes, |field| {
        match field {
            Field::Bytes(1, value) => user = Some(address(NAME, "user", value)?),
            Field::Bytes(2, value) => order.coin = text(NAME, "coin", value)?,
            Field::Bytes(3, value) => side = Some(read_side(NAME, value)?),
            Field::Bytes(4, value) => limit_px = Some(dec(NAME, "limit_px", value)?),
            Field::Bytes(5, value) => sz = Some(dec(NAME, "sz", value)?),
            Field::Varint(6, value) => order.oid = value,
            Field::Varint(7, value) => order.timestamp = value,
            Field::Bytes(8, value) => order.trigger_condition = text(NAME, "trigger_condition", value)?,
            Field::Varint(9, value) => order.is_trigger = value != 0,
            Field::Bytes(10, value) => order.trigger_px = dec(NAME, "trigger_px", value)?,
            Field::Varint(11, value) => order.is_position_tpsl = value != 0,
            Field::Varint(12, value) => order.reduce_only = value != 0,
            Field::Bytes(13, value) => order.order_type = text(NAME, "order_type", value)?,
            Field::Bytes(14, value) => order.tif = Some(text(NAME, "tif", value)?),
            Field::Bytes(15, value) => order.cloid = Some(text(NAME, "cloid", value)?),
            Field::Varint(16, value) => order.synthetic = value != 0,
            _ => {}
        }
        Ok(())
    })?;
    order.user = required(NAME, "user", user)?;
    order.side = required(NAME, "side", side)?;
    order.limit_px = required(NAME, "limit_px", limit_px)?;
    order.sz = required(NAME, "sz", sz)?;
    Ok(order)
}

/// `L4BookDiff`: time 1, block_number 2, data 3.
fn read_diff(bytes: &[u8]) -> Result<L4Diff, BadMessage> {
    const NAME: &str = "L4BookDiff";
    let mut diff = L4Diff { time: 0, block_number: 0, json: String::new() };
    each(NAME, bytes, |field| {
        match field {
            Field::Varint(1, value) => diff.time = value,
            Field::Varint(2, value) => diff.block_number = value,
            Field::Bytes(3, value) => diff.json = text(NAME, "data", value)?,
            _ => {}
        }
        Ok(())
    })?;
    Ok(diff)
}

/// Calls `on` with each field of `bytes`, stopping at the first error.
fn each<'a>(
    name: &'static str,
    bytes: &'a [u8],
    mut on: impl FnMut(Field<'a>) -> Result<(), BadMessage>,
) -> Result<(), BadMessage> {
    for field in Reader::new(bytes) {
        on(field.map_err(|error| BadMessage::wire(name, error))?)?;
    }
    Ok(())
}

fn text(name: &'static str, field: &str, bytes: &[u8]) -> Result<String, BadMessage> {
    std::str::from_utf8(bytes)
        .map(ToOwned::to_owned)
        .map_err(|_| BadMessage::new(name, format!("{field} is not UTF-8")))
}

fn dec(name: &'static str, field: &str, bytes: &[u8]) -> Result<Dec, BadMessage> {
    let value = std::str::from_utf8(bytes).map_err(|_| BadMessage::new(name, format!("{field} is not UTF-8")))?;
    Dec::parse(value).map_err(|error| BadMessage::new(name, format!("{field} `{value}`: {error}")))
}

fn address(name: &'static str, field: &str, bytes: &[u8]) -> Result<Address, BadMessage> {
    let value = std::str::from_utf8(bytes).map_err(|_| BadMessage::new(name, format!("{field} is not UTF-8")))?;
    value.parse().map_err(|error| BadMessage::new(name, format!("{field} `{value}`: {error}")))
}

fn read_side(name: &'static str, bytes: &[u8]) -> Result<Side, BadMessage> {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(Side::parse)
        .ok_or_else(|| BadMessage::new(name, format!("side `{}`", String::from_utf8_lossy(bytes))))
}

fn required<T>(name: &'static str, field: &str, value: Option<T>) -> Result<T, BadMessage> {
    value.ok_or_else(|| BadMessage::new(name, format!("no {field}")))
}

#[cfg(test)]
#[path = "tests/market.rs"]
mod tests;
