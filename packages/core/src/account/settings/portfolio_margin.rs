//! `userPortfolioMargin`: portfolio margin on or off for an account, user-signed. The other way to
//! turn it on is [`UserSetAbstraction`](crate::account::UserSetAbstraction) with
//! [`AbstractionMode::PortfolioMargin`](crate::account::AbstractionMode::PortfolioMargin), which the
//! docs name.

use crate::account::{ActionKind, Signers};
use crate::utils::Address;
use crate::utils::sign::{Field, NonceKey, UserAction, UserSigned};

/// `userPortfolioMargin`: `{user, enabled, nonce}`, signed by the account's own wallet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserPortfolioMargin {
    user: Address,
    enabled: bool,
    nonce: u64,
}

impl UserPortfolioMargin {
    /// User-signed: only the account's own key.
    pub const KEY: Signers = ActionKind::UserPortfolioMargin.signers();

    /// Portfolio margin on (`enabled`) or off for `user`, signed at `nonce`.
    #[must_use]
    pub const fn new(user: Address, enabled: bool, nonce: u64) -> UserPortfolioMargin {
        UserPortfolioMargin { user, enabled, nonce }
    }
}

impl UserAction for UserPortfolioMargin {
    fn user_signed(&self) -> UserSigned<'_> {
        UserSigned::new(
            "userPortfolioMargin",
            "HyperliquidTransaction:UserPortfolioMargin",
            NonceKey::Nonce,
            self.nonce,
        )
        .field("user", Field::Address(self.user))
        .field("enabled", Field::Bool(self.enabled))
    }
}
