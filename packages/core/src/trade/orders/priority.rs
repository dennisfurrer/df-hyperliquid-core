//! Order priority: a rate, paid in HYPE from the account's undelegated staking balance, that sorts an
//! order action ahead of others. It is posted as the action's `grouping`, `{"p":n}`, where `n` is a
//! share of the notional in hundred-millionths. The venue takes it on perps and spot, for orders
//! that are all IOC or all post-only (ALO) and not reduce-only.
//!
//! - IOC: charged on what fills. Each basis point takes about 45 ms off the time to execution, up to
//!   8 ([`PriorityRate::FASTEST_IOC`]). Over 8, the orders a proposer executes in the same 70 ms are
//!   sorted by their rate. Every cancel still goes first.
//! - ALO: charged on what rests, whether or not it fills. The orders that joined a price level in the
//!   last 400 ms are sorted by their rate.
//!
//! The figures are the docs' priority fees page of 2026-12-24.

use crate::trade::orders::{Order, Tif};
use crate::utils::sign::Map;
use crate::utils::{AssetKind, Dec, Round};
use std::fmt;

/// What an order action pays for priority, a share of its notional in hundred-millionths: 10000 is
/// one basis point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PriorityRate(u32);

impl PriorityRate {
    /// 8 basis points: the most that makes an IOC order faster.
    pub const FASTEST_IOC: PriorityRate = PriorityRate(80_000);
    /// 100% of the notional: the most the venue takes.
    pub const MOST: PriorityRate = PriorityRate(100_000_000);

    /// `p` as posted: hundred-millionths of the notional, 1 to 100000000. `None` for any other.
    #[must_use]
    pub const fn from_units(units: u32) -> Option<PriorityRate> {
        match units >= 1 && units <= PriorityRate::MOST.0 {
            true => Some(PriorityRate(units)),
            false => None,
        }
    }

    /// From basis points: `2.5` is 25000. `None` for more than four decimals, zero or less, or over
    /// 10000 basis points.
    #[must_use]
    pub fn from_basis_points(rate: Dec) -> Option<PriorityRate> {
        if rate.places() > 4 {
            return None;
        }
        PriorityRate::from_units(u32::try_from(rate.units_at(4, Round::Down)?).ok()?)
    }

    /// `p` as posted.
    #[must_use]
    pub const fn units(self) -> u32 {
        self.0
    }

    /// `{"p":n}`, in place of the grouping.
    #[must_use]
    pub fn wire(self) -> Map {
        Map::new().put("p", self.0)
    }
}

/// In basis points: `2.5 bps`.
impl fmt::Display for PriorityRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bps", Dec::lit::<4>(i128::from(self.0)).to_wire())
    }
}

/// Why the venue would not take a priority rate on these orders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BadPriority {
    /// One of the orders is on an outcome.
    #[error("the venue takes a priority rate on perps and spot, not on an outcome")]
    Outcome,
    /// The orders are not all IOC, nor all post-only without reduce-only.
    #[error("a priority rate goes on orders that are all IOC, or all post-only (ALO) and not reduce-only")]
    Orders,
    /// The action is grouped: its take profit and stop loss are triggers, and the rate goes in the same key.
    #[error("a grouped order action has no room for a priority rate")]
    Grouped,
}

/// Whether the venue takes a priority rate on `orders`, sent together.
pub(super) fn allowed(orders: &[Order]) -> Result<(), BadPriority> {
    if orders.iter().any(|order| order.asset().kind() == AssetKind::Outcome) {
        return Err(BadPriority::Outcome);
    }
    let ioc = |order: &Order| order.tif() == Some(Tif::Ioc);
    let post_only = |order: &Order| order.tif() == Some(Tif::Alo) && !order.is_reduce_only();
    match orders.iter().all(ioc) || orders.iter().all(post_only) {
        true => Ok(()),
        false => Err(BadPriority::Orders),
    }
}

#[cfg(test)]
#[path = "tests/priority.rs"]
mod tests;
