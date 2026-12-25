//! `topUpIsolatedOnlyMargin`: brings an isolated position to a leverage by adding the USDC that
//! takes, where [`UpdateIsolatedMargin`](crate::trade::UpdateIsolatedMargin) names the USDC.

use crate::account::{ActionKind, Signers};
use crate::trade::error::TradeError;
use crate::trade::margin::MarginMode;
use crate::trade::ticket::{Market, Refusal};
use crate::utils::sign::{L1Action, Map};
use crate::utils::{Asset, Dec};

/// `topUpIsolatedOnlyMargin`: `{type, asset, leverage}`, the leverage a decimal string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopUpIsolatedOnlyMargin {
    asset: Asset,
    leverage: Dec,
}

impl TopUpIsolatedOnlyMargin {
    /// L1: an agent may sign it for its master.
    pub const KEY: Signers = ActionKind::TopUpIsolatedOnlyMargin.signers();

    /// Margin into the isolated position on `asset` until its leverage is `leverage`, which may have
    /// decimals: `2.5`.
    pub fn new(asset: Asset, leverage: Dec) -> Result<TopUpIsolatedOnlyMargin, TradeError> {
        match leverage.is_positive() {
            true => Ok(TopUpIsolatedOnlyMargin { asset, leverage }),
            false => Err(TradeError::TargetLeverage(leverage)),
        }
    }

    /// The perp's asset id.
    #[must_use]
    pub const fn asset(&self) -> Asset {
        self.asset
    }

    /// The leverage the position is brought to.
    #[must_use]
    pub const fn leverage(&self) -> Dec {
        self.leverage
    }
}

impl L1Action for TopUpIsolatedOnlyMargin {
    fn action(&self) -> Map {
        Map::new()
            .put("type", "topUpIsolatedOnlyMargin")
            .put("asset", self.asset)
            .put("leverage", self.leverage.to_wire())
    }
}

/// `topUpIsolatedOnlyMargin` on an isolated `position` (signed `szi`), refused for a spot market, for
/// no position and for a cross one.
pub fn top_up(
    market: &Market,
    position: Dec,
    mode: MarginMode,
    leverage: Dec,
) -> Result<TopUpIsolatedOnlyMargin, Refusal> {
    if market.is_spot() {
        return Err(Refusal::Spot("margin"));
    }
    if position.is_zero() {
        return Err(Refusal::NoPosition);
    }
    if mode == MarginMode::Cross {
        return Err(Refusal::CrossPosition);
    }
    Ok(TopUpIsolatedOnlyMargin::new(market.asset(), leverage)?)
}

#[cfg(test)]
#[path = "tests/top_up.rs"]
mod tests;
