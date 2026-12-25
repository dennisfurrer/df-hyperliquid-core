//! `allBorrowLendReserveStates`, `borrowLendReserveState` and
//! `borrowLendUserState`. Figures are the venue's decimal strings; rates and
//! utilization are fractions (0.05 is 5%). A token is its spot index, from the
//! caller's `spotMeta`: HYPE is 150 on mainnet and 1105 on testnet.

use crate::client::{ApiError, Transport, info, info_request, user_request};
use crate::utils::{Address, Dec, Figure, Json};
use serde::Deserialize;

/// `{"type":"allBorrowLendReserveStates"}`.
#[must_use]
pub fn all_reserve_states_request() -> String {
    info_request("allBorrowLendReserveStates", &[])
}

/// `{"type":"borrowLendReserveState","token":..}`. A token with no reserve is
/// answered HTTP 500.
#[must_use]
pub fn reserve_state_request(token: u32) -> String {
    info_request("borrowLendReserveState", &[("token", Json::Number(token.to_string()))])
}

/// `{"type":"borrowLendUserState","user":..}`.
#[must_use]
pub fn user_state_request(user: Address) -> String {
    user_request("borrowLendUserState", user)
}

/// Every reserve, as `[token index, state]` pairs.
pub async fn all_reserve_states(transport: &impl Transport) -> Result<Vec<(u32, ReserveState)>, ApiError> {
    info(transport, all_reserve_states_request()).await
}

/// One token's reserve.
pub async fn reserve_state(transport: &impl Transport, token: u32) -> Result<ReserveState, ApiError> {
    info(transport, reserve_state_request(token)).await
}

/// An account's lending positions and health.
pub async fn user_state(transport: &impl Transport, user: Address) -> Result<UserState, ApiError> {
    info(transport, user_state_request(user)).await
}

/// One token's reserve.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ReserveState {
    /// What a borrower pays a year.
    pub borrow_yearly_rate: Dec,
    /// What a supplier earns a year.
    pub supply_yearly_rate: Dec,
    /// The reserve's balance, in the token: what it can still lend. Live it is
    /// near, but not exactly, supplied less borrowed.
    pub balance: Dec,
    /// Borrowed over supplied.
    pub utilization: Dec,
    /// In USDC.
    pub oracle_px: Dec,
    /// How much of the token's value backs a borrow; 0 where it backs none.
    pub ltv: Dec,
    /// Everything supplied to the reserve, in the token (`totalSupplied`).
    pub total_supplied: Dec,
    /// Everything borrowed from the reserve, in the token (`totalBorrowed`).
    pub total_borrowed: Dec,
}

/// The reserve of `token` among `reserves`.
#[must_use]
pub fn reserve(reserves: &[(u32, ReserveState)], token: u32) -> Option<&ReserveState> {
    reserves.iter().find(|(index, _)| *index == token).map(|(_, reserve)| reserve)
}

/// An account's lending: a position per token it ever touched, and its
/// health.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct UserState {
    /// `[token index, position]` pairs; zero rows stay listed.
    #[serde(default)]
    pub token_to_state: Vec<(u32, Position)>,
    /// The venue's word: `healthy`, `atRisk` (seen live on a portfolio-margin account),
    /// `marketLiquidatable` or `backstopLiquidatable`, as `@nktkas/hyperliquid` 0.33.3 lists them.
    pub health: String,
    /// `null` while nothing is borrowed.
    #[serde(default)]
    pub health_factor: Option<Figure>,
}

/// How near liquidation the venue says an account's lending is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Risk {
    /// `healthy`.
    Safe,
    /// `atRisk`, or a word not seen yet: worth a warning.
    Near,
    /// `marketLiquidatable`, `backstopLiquidatable` or `liquidatable`.
    Liquidatable,
}

impl UserState {
    /// The position in `token`; `None` when the account never touched it.
    #[must_use]
    pub fn position(&self, token: u32) -> Option<&Position> {
        self.token_to_state.iter().find(|(index, _)| *index == token).map(|(_, position)| position)
    }

    /// The positions that hold or owe anything.
    pub fn positions(&self) -> impl Iterator<Item = (u32, &Position)> {
        self.token_to_state
            .iter()
            .filter(|(_, position)| !position.supply.value.is_zero() || !position.borrow.value.is_zero())
            .map(|(token, position)| (*token, position))
    }

    /// What is supplied of `token` now, interest in; zero for none.
    #[must_use]
    pub fn supplied(&self, token: u32) -> Dec {
        self.position(token).map_or(Dec::ZERO, |position| position.supply.value)
    }

    /// What is owed of `token` now, interest in; zero for none.
    #[must_use]
    pub fn borrowed(&self, token: u32) -> Dec {
        self.position(token).map_or(Dec::ZERO, |position| position.borrow.value)
    }

    /// Whether the venue says `healthy`.
    #[must_use]
    pub fn is_healthy(&self) -> bool {
        self.health == "healthy"
    }

    /// The venue's word as a [`Risk`]: a word this build does not know reads as [`Risk::Near`].
    #[must_use]
    pub fn risk(&self) -> Risk {
        match self.health.as_str() {
            "healthy" => Risk::Safe,
            "marketLiquidatable" | "backstopLiquidatable" | "liquidatable" => Risk::Liquidatable,
            _ => Risk::Near,
        }
    }

    /// The health factor as written, while something is borrowed.
    #[must_use]
    pub fn factor(&self) -> Option<Dec> {
        self.health_factor.as_ref().and_then(Figure::to_dec)
    }
}

/// One token's position: what is borrowed and what is supplied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[non_exhaustive]
pub struct Position {
    /// What is borrowed; zero when the venue leaves it out.
    #[serde(default)]
    pub borrow: Basis,
    /// What is supplied; zero when the venue leaves it out.
    #[serde(default)]
    pub supply: Basis,
}

/// `value` is what is held or owed now, in the token; `basis` what went in.
/// A live portfolio-margin account wrote positions with no `basis`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[non_exhaustive]
pub struct Basis {
    /// What went in, in the token; zero when the venue leaves it out.
    #[serde(default)]
    pub basis: Dec,
    /// What is held or owed now, in the token.
    pub value: Dec,
}

impl Basis {
    /// The interest earned or owed so far: the value less the basis.
    #[must_use]
    pub fn interest(&self) -> Option<Dec> {
        self.value.checked_sub(self.basis)
    }
}

#[cfg(test)]
#[path = "tests/lend.rs"]
mod tests;
