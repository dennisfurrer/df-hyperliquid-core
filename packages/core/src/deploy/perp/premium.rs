//! How far a perp's book is from its oracle price, which is what its funding is worked out from: one
//! of two formulas a deployer picks for each asset (`setFundingPremiumFormulas`).
//!
//! The impact bid and ask are the average prices a market sell and a market buy of the impact
//! notional would get.

/// The formula a perp's funding premium is worked out with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum PremiumFormula {
    /// `m`, what every asset starts with: the middle of the impact bid and ask over the oracle price,
    /// less one.
    #[default]
    ImpactMid,
    /// `s`: how far the oracle price is outside the impact bid and ask, over the oracle price; zero
    /// while it is between them.
    ImpactSpread,
}

impl PremiumFormula {
    /// The letter sent: `m` or `s`.
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            PremiumFormula::ImpactMid => "m",
            PremiumFormula::ImpactSpread => "s",
        }
    }

    /// From the letter; `None` for one this build does not know.
    #[must_use]
    pub fn from_wire(letter: &str) -> Option<PremiumFormula> {
        [PremiumFormula::ImpactMid, PremiumFormula::ImpactSpread].into_iter().find(|formula| formula.wire() == letter)
    }
}
