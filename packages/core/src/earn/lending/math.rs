//! The reserve math: utilization, the borrow and supply rates, what a holding
//! is worth and backs, and what an account can still borrow. Exact, to the
//! ten places the venue writes rates in.
//!
//! The rules are the venue's portfolio-margin docs, checked against every
//! reserve on file (mainnet and testnet): utilization is borrowed over
//! supplied, and suppliers earn the borrow rate times utilization less the
//! tenth the protocol keeps.

use crate::client::USDC_INDEX;
use crate::earn::lending::state::{ReserveState, Risk, UserState, reserve};
use crate::utils::{Dec, Round};

/// Rates and utilization are written to ten places.
pub const RATE_PLACES: u32 = 10;

/// The share of borrowers' interest the protocol keeps "as a buffer for
/// future liquidations": a tenth.
pub const PROTOCOL_SHARE: Dec = Dec::lit::<1>(1);

/// The most USDC one account may owe: the docs' user borrow cap.
pub const USER_BORROW_CAP: Dec = Dec::from_int(50_000_000);

/// The most USDC every account together may owe: the docs' global borrow cap.
pub const GLOBAL_BORROW_CAP: Dec = Dec::from_int(500_000_000);

/// The most of a collateral that backs one account's borrowing: the docs' user supply caps, by the spot
/// token's name (BTC is `UBTC` in spot).
pub const USER_SUPPLY_CAPS: [(&str, Dec); 2] = [("HYPE", Dec::from_int(1_000_000)), ("UBTC", Dec::from_int(200))];

/// The borrow rate's floor, 5% a year.
const BASE_RATE: Dec = Dec::lit::<2>(5);
/// Where the rate turns up: 80% utilization.
const KINK: Dec = Dec::lit::<1>(8);
/// How steeply past the kink: 4.75 a unit of utilization.
const SLOPE: Dec = Dec::lit::<2>(475);

/// The yearly borrow rate at `utilization`: `0.05 + 4.75 * max(0, u - 0.8)`,
/// the docs' rule for stablecoins. Every reserve on file, each under 80%,
/// charges the floor.
#[must_use]
pub fn borrow_rate(utilization: Dec) -> Dec {
    let past = utilization.checked_sub(KINK).unwrap_or(Dec::ZERO).max(Dec::ZERO);
    past.checked_mul(SLOPE).and_then(|steep| steep.checked_add(BASE_RATE)).unwrap_or(BASE_RATE)
}

/// What suppliers earn a year: the borrow rate times utilization, less the
/// protocol's share, to ten places.
#[must_use]
pub fn supply_rate(borrow_rate: Dec, utilization: Dec) -> Dec {
    let kept = Dec::ONE.checked_sub(PROTOCOL_SHARE).unwrap_or(Dec::ONE);
    borrow_rate
        .checked_mul(utilization)
        .and_then(|earned| earned.checked_mul(kept))
        .map_or(Dec::ZERO, |rate| rate.round(RATE_PLACES, Round::Nearest))
}

impl ReserveState {
    /// Borrowed over supplied, to ten places: what `utilization` should say.
    /// Zero while nothing is supplied.
    #[must_use]
    pub fn utilization_now(&self) -> Option<Dec> {
        match self.total_supplied.is_zero() {
            true => Some(Dec::ZERO),
            false => ratio(self.total_borrowed, self.total_supplied),
        }
    }

    /// [`supply_rate`] at this reserve's rate and utilization: what
    /// `supplyYearlyRate` should say.
    #[must_use]
    pub fn supply_rate_now(&self) -> Dec {
        supply_rate(self.borrow_yearly_rate, self.utilization)
    }

    /// What the reserve can still lend, in the token.
    #[must_use]
    pub const fn lendable(&self) -> Dec {
        self.balance
    }

    /// `amount` of the token in USDC at the oracle price.
    #[must_use]
    pub fn value_of(&self, amount: Dec) -> Option<Dec> {
        amount.checked_mul(self.oracle_px)
    }

    /// How much USDC `amount` of the token backs: its value at its loan to
    /// value. Zero for a token that backs nothing (USDC itself).
    #[must_use]
    pub fn backing(&self, amount: Dec) -> Option<Dec> {
        self.value_of(amount)?.checked_mul(self.ltv)
    }
}

/// `part / whole` to [`RATE_PLACES`], the nearest, both not negative.
fn ratio(part: Dec, whole: Dec) -> Option<Dec> {
    if part < Dec::ZERO || whole <= Dec::ZERO {
        return None;
    }
    part.checked_div(whole, RATE_PLACES, Round::Nearest)
}

/// What an account can still borrow, in USDC: what it has supplied at each token's oracle price and
/// loan to value, less everything it owes, and no more than USDC's reserve can lend and the two caps
/// leave ([`USER_BORROW_CAP`], [`GLOBAL_BORROW_CAP`]). Nothing once the venue calls the account
/// liquidatable. A token held in spot backs nothing until it is supplied; a portfolio-margin account's
/// holdings are supplied as they are. A caller holding the spot state should also cap it at USDC's
/// `tokenToAvailableAfterMaintenance`.
///
/// What an account supplies past [`USER_SUPPLY_CAPS`] backs nothing, but is counted here: a reserve does
/// not say which token it is. For an account that holds more, hand in a `state` with no more than the cap.
#[must_use]
pub fn still_borrowable(reserves: &[(u32, ReserveState)], state: &UserState) -> Dec {
    let Some(usdc) = reserve(reserves, USDC_INDEX) else { return Dec::ZERO };
    if state.risk() == Risk::Liquidatable {
        return Dec::ZERO;
    }
    let sum = |sum: Dec, value: Dec| sum.checked_add(value).unwrap_or(sum);
    let backed = state
        .positions()
        .filter_map(|(token, position)| reserve(reserves, token)?.backing(position.supply.value))
        .fold(Dec::ZERO, sum);
    let owed = state
        .positions()
        .filter_map(|(token, position)| reserve(reserves, token)?.value_of(position.borrow.value))
        .fold(Dec::ZERO, sum);
    let left = |cap: Dec, borrowed: Dec| cap.checked_sub(borrowed).unwrap_or(Dec::ZERO);
    left(backed, owed)
        .min(usdc.lendable())
        .min(left(USER_BORROW_CAP, state.borrowed(USDC_INDEX)))
        .min(left(GLOBAL_BORROW_CAP, usdc.total_borrowed))
        .max(Dec::ZERO)
}

/// [`still_borrowable`]. `held` changes nothing: what an account holds in spot backs no borrow until
/// it is supplied. It used to be counted in place of what is supplied.
#[deprecated(since = "1.1.0", note = "a held token backs nothing until it is supplied: use `still_borrowable`")]
#[must_use]
pub fn borrowable(held: &[(u32, Dec)], reserves: &[(u32, ReserveState)], state: &UserState) -> Dec {
    let _ = held;
    still_borrowable(reserves, state)
}

#[cfg(test)]
#[path = "tests/math.rs"]
mod tests;
