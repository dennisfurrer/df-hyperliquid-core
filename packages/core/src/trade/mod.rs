//! Orders on every market: place, cancel, modify, TWAP, TP/SL, trailing stops, priority, leverage and
//! margin, builder fees, outcome splits and fees, and the ticket that turns an intent into the exact
//! action.

pub mod action;
pub mod answer;
pub mod builder;
pub mod error;
pub mod manage;
pub mod margin;
pub mod orders;
pub mod outcomes;
pub mod ticket;

pub use crate::utils::sign::L1Action;
pub use crate::utils::{Asset, AssetKind};
pub use action::TradeAction;
pub use answer::{CancelAnswer, OrderAnswer, TwapAnswer};
pub use builder::{
    Approval, ApprovalRefused, Approved, BadShares, Builder, BuilderFee, BuilderSetting, FeeRule, MOST_SUB_BUILDERS,
    OUTCOME_BUILDER_CAP, OverCap, PERP_BUILDER_CAP, SPOT_BUILDER_CAP, SubBuilder, WHOLE_FEE,
};
pub use error::TradeError;
pub use manage::{BatchModify, Cancel, CancelByCloid, Change, Modify, Noop, OrderRef, ScheduleCancel, TooSoon};
pub use margin::{
    FLAT_TABLES_BELOW, LeverageError, MarginMode, MarginTable, MarginTier, TopUpIsolatedOnlyMargin,
    UpdateIsolatedMargin, UpdateLeverage, add_margin, checked_leverage, remove_margin,
};
pub use orders::{
    BadPriority, BadTrailingStop, Cloid, Close, Covers, Exit, ExitPrice, Grouping, Order, OrderIntent, OrderType,
    PlaceOrder, Price, PriorityRate, Retracement, Scale, Side, Tif, Tpsl, TrailingStop, TriggerIntent, Twap,
    TwapCancel, TwapIntent, TwapStart,
};
pub use ticket::{Amount, Market, Refusal};

#[cfg(test)]
#[path = "tests/ticket_support.rs"]
pub(crate) mod ticket_support;
