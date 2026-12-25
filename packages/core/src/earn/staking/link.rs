//! Linking a staking account to a trading account, so what the first stakes lowers the fees the second
//! pays. The trading account asks, naming the staking account, and the staking account finalizes,
//! naming the trading account: [`LinkStakingUser`] both times. The link is permanent.
//!
//! Both accounts must belong to one person. The staking account can then lock the trading account for
//! good, with everything in it, and a year later is given what it held
//! ([`StakingLinkDisableTradingUser`]). [`UserFees::staking_link`](crate::account::UserFees::staking_link)
//! reads where a link stands.

use crate::account::{ActionKind, Signers};
use crate::utils::Address;
use crate::utils::sign::{Field, NonceKey, UserAction, UserSigned};
use serde::Deserialize;

/// `linkStakingUser`: `{user, isFinalize, nonce}`, user-signed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkStakingUser {
    user: Address,
    is_finalize: bool,
    nonce: u64,
}

impl LinkStakingUser {
    /// User-signed: only the account's own key.
    pub const KEY: Signers = ActionKind::LinkStakingUser.signers();

    /// The trading account asks to be linked to `staking_user`, which must be the same person's: once
    /// linked, it can take everything the trading account holds.
    #[must_use]
    pub const fn request(staking_user: Address, nonce: u64) -> LinkStakingUser {
        LinkStakingUser { user: staking_user, is_finalize: false, nonce }
    }

    /// The staking account takes up `trading_user`'s request. The link is permanent, and the staking
    /// account keeps no staking discount of its own.
    #[must_use]
    pub const fn finalize(trading_user: Address, nonce: u64) -> LinkStakingUser {
        LinkStakingUser { user: trading_user, is_finalize: true, nonce }
    }
}

impl UserAction for LinkStakingUser {
    fn user_signed(&self) -> UserSigned<'_> {
        UserSigned::new("linkStakingUser", "HyperliquidTransaction:LinkStakingUser", NonceKey::Nonce, self.nonce)
            .field("user", Field::Address(self.user))
            .field("isFinalize", Field::Bool(self.is_finalize))
    }
}

/// `stakingLinkDisableTradingUser`: `{tradingUser, nonce}`, user-signed by the staking account. It
/// cannot be undone: the trading account can do nothing more, and a year later what it holds goes to
/// the staking account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StakingLinkDisableTradingUser {
    trading_user: Address,
    nonce: u64,
}

impl StakingLinkDisableTradingUser {
    /// User-signed: only the account's own key.
    pub const KEY: Signers = ActionKind::StakingLinkDisableTradingUser.signers();

    /// Locks `trading_user`, linked to the account that signs, for good.
    #[must_use]
    pub const fn new(trading_user: Address, nonce: u64) -> StakingLinkDisableTradingUser {
        StakingLinkDisableTradingUser { trading_user, nonce }
    }
}

impl UserAction for StakingLinkDisableTradingUser {
    fn user_signed(&self) -> UserSigned<'_> {
        UserSigned::new(
            "stakingLinkDisableTradingUser",
            "HyperliquidTransaction:StakingLinkDisableTradingUser",
            NonceKey::Nonce,
            self.nonce,
        )
        .field("tradingUser", Field::Address(self.trading_user))
    }
}

/// Where an account's link stands (`stakingLink` in `userFees`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[non_exhaustive]
pub enum StakingLink {
    /// This trading account asked, and the staking account has not finalized.
    Requested {
        /// The staking account asked (`stakingUser`).
        staking_user: Address,
    },
    /// This is the trading account of a link: its fees are lowered by what the other stakes.
    TradingUser {
        /// The staking account it is linked to (`stakingUser`).
        staking_user: Address,
    },
    /// This is the staking account of a link.
    StakingUser {
        /// The trading account it is linked to (`tradingUser`).
        trading_user: Address,
    },
    /// A state this build does not know.
    #[serde(other)]
    Unknown,
}

#[cfg(test)]
#[path = "tests/link.rs"]
mod tests;
