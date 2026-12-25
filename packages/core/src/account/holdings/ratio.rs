//! How near liquidation a unified account stands. The venue says a portfolio-margin account's ratio in
//! its spot state and nothing for a unified one, whose ratio its docs have clients work out from every
//! dex's clearinghouse and the spot balances.

use std::collections::BTreeMap;

use crate::account::holdings::keeping::Keeping;
use crate::account::holdings::perps::MarginMode;
use crate::account::holdings::standing::Standing;
use crate::account::holdings::usable::Collateral;
use crate::utils::{Dec, Round};

/// The places a ratio is kept to, as the venue writes a portfolio-margin account's.
const RATIO_PLACES: u32 = 10;

impl Standing {
    /// The unified account ratio, by the docs' formula: for each collateral token, the maintenance margin
    /// its dexes' cross positions need over the token's spot balance less what isolated positions hold of
    /// it; the highest of them. At 1 the cross positions need all that backs them, and past it they are
    /// liquidated. Zero with no cross position.
    ///
    /// It is also 1 where cross positions need margin and nothing at all is left to back them, which the
    /// formula gives no number for and the docs' example leaves out. So read 1 as liquidation as well, and
    /// not as less near to it than 5.
    ///
    /// Read every dex the account trades on first: one left out is not counted. `None` when spot was not
    /// read, on any other mode, or past what a `Dec` counts.
    #[must_use]
    pub fn unified_ratio(&self, collateral: &Collateral) -> Option<Dec> {
        let spot = self.spot.as_ref().filter(|_| self.keeping() == Keeping::Unified)?;
        let mut margins: BTreeMap<u32, (Dec, Dec)> = BTreeMap::new();
        for dex in &self.dexes {
            let (cross, isolated) = margins.entry(collateral.of(&dex.dex)).or_default();
            *cross = cross.checked_add(dex.state.cross_maintenance_margin_used)?;
            for position in dex.state.positions().filter(|position| position.leverage.mode() == MarginMode::Isolated) {
                *isolated = isolated.checked_add(position.margin_used)?;
            }
        }
        margins.into_iter().filter(|(_, (cross, _))| cross.is_positive()).try_fold(
            Dec::ZERO,
            |highest, (token, (cross, isolated))| {
                let total = spot.balance(token).map_or(Dec::ZERO, |row| row.total);
                let backing = total.checked_sub(isolated)?;
                let ratio = match backing.is_positive() {
                    true => cross.checked_div(backing, RATIO_PLACES, Round::Nearest)?,
                    false => Dec::ONE,
                };
                Some(highest.max(ratio))
            },
        )
    }
}

#[cfg(test)]
#[path = "tests/ratio.rs"]
mod tests;
