//! Sub-builders: accounts a builder's fee is split with, up to five to an order. Each takes a share
//! in thousandths of a percent of the fee, and the builder the rest.

use crate::utils::Address;
use crate::utils::sign::{Map, Value};

/// The most sub-builders an order may name.
pub const MOST_SUB_BUILDERS: usize = 5;

/// The whole of a builder's fee, in the thousandths of a percent a share is counted in.
pub const WHOLE_FEE: u32 = 100_000;

/// An account that takes part of a builder's fee: `{b, s}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubBuilder {
    address: Address,
    share: u32,
}

/// Why the venue would not take a builder's sub-builders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BadShares {
    /// More than [`MOST_SUB_BUILDERS`]; how many were given.
    #[error("an order names at most {MOST_SUB_BUILDERS} sub-builders, not {0}")]
    Count(usize),
    /// A sub-builder with a share of nothing.
    #[error("the share of sub-builder {0} is zero")]
    Nothing(Address),
    /// Shares over the whole fee; their sum, in thousandths of a percent.
    #[error("sub-builders share at most the whole fee, {WHOLE_FEE} thousandths of a percent, not {0}")]
    TooMuch(u64),
}

impl SubBuilder {
    /// `share` thousandths of a percent of the builder's fee to `address`, an account the venue
    /// already knows: 50000 is half.
    #[must_use]
    pub const fn new(address: Address, share: u32) -> SubBuilder {
        SubBuilder { address, share }
    }

    /// `b`: who takes the share.
    #[must_use]
    pub const fn address(&self) -> Address {
        self.address
    }

    /// `s`: the share, in thousandths of a percent of the builder's fee.
    #[must_use]
    pub const fn share(&self) -> u32 {
        self.share
    }

    fn wire(self) -> Map {
        Map::new().put("b", self.address.to_hex()).put("s", self.share)
    }
}

/// Up to five sub-builders held in place, so a [`Builder`](crate::trade::Builder) stays `Copy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Shares([Option<SubBuilder>; MOST_SUB_BUILDERS]);

impl Shares {
    /// No sub-builders.
    pub(super) const NONE: Shares = Shares([None; MOST_SUB_BUILDERS]);

    pub(super) fn new(shares: &[SubBuilder]) -> Result<Shares, BadShares> {
        if shares.len() > MOST_SUB_BUILDERS {
            return Err(BadShares::Count(shares.len()));
        }
        if let Some(nothing) = shares.iter().find(|sub| sub.share == 0) {
            return Err(BadShares::Nothing(nothing.address));
        }
        let sum: u64 = shares.iter().map(|sub| u64::from(sub.share)).sum();
        if sum > u64::from(WHOLE_FEE) {
            return Err(BadShares::TooMuch(sum));
        }
        let mut held = Shares::NONE;
        for (place, sub) in held.0.iter_mut().zip(shares) {
            *place = Some(*sub);
        }
        Ok(held)
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = SubBuilder> + '_ {
        self.0.iter().filter_map(|sub| *sub)
    }

    /// `s`: each `{b, s}`; `None` for none, when the key is left out.
    pub(super) fn wire(&self) -> Option<Value> {
        self.0[0].is_some().then(|| Value::array(self.iter().map(SubBuilder::wire)))
    }
}

#[cfg(test)]
#[path = "tests/share.rs"]
mod tests;
