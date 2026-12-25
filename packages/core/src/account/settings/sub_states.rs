//! `subAccounts2`: a master's subaccounts, each with its state on every dex it uses, where
//! [`sub_accounts`](crate::account::settings::sub_accounts) gives the main dex's alone. The docs do
//! not list it; the shape is what mainnet answered on 2026-12-24.

use crate::account::holdings::perps::ClearinghouseState;
use crate::account::holdings::spot::SpotState;
use crate::account::settings::mode::Abstraction;
use crate::account::settings::subaccounts::AccountRef;
use crate::client::{ApiError, Transport, info, user_request};
use crate::utils::{Address, Dec};
use serde::Deserialize;

/// `{"type":"subAccounts2","user":<master>}`.
#[must_use]
pub fn sub_account_states_request(master: Address) -> String {
    user_request("subAccounts2", master)
}

/// A master's subaccounts with their states. The venue answers `null`, not `[]`, for none. Weighs 20.
pub async fn sub_account_states(
    transport: &impl Transport,
    master: Address,
) -> Result<Vec<SubAccountStates>, ApiError> {
    let subs: Option<Vec<SubAccountStates>> = info(transport, sub_account_states_request(master)).await?;
    Ok(subs.unwrap_or_default())
}

/// One subaccount with its perp states, spot balances and mode.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SubAccountStates {
    /// The subaccount's name; empty when the venue leaves it out.
    #[serde(default)]
    pub name: String,
    /// The subaccount's address (`subAccountUser`).
    pub sub_account_user: Address,
    /// The master's address.
    pub master: Address,
    /// The state on each perp dex it uses, by the dex's name (`dexToClearinghouseState`): `""` the
    /// main one. Empty for a subaccount that has used none.
    #[serde(default)]
    pub dex_to_clearinghouse_state: Vec<(String, ClearinghouseState)>,
    /// Its spot balances (`spotState`); `None` when not sent.
    #[serde(default)]
    pub spot_state: Option<SpotState>,
    /// Its mode; `None`, for one never set, reads as [`Abstraction::Default`] from [`Self::mode`].
    #[serde(default)]
    pub abstraction: Option<Abstraction>,
}

impl SubAccountStates {
    /// Acting for it, as its master.
    #[must_use]
    pub const fn account(&self) -> AccountRef {
        AccountRef::sub(self.master, self.sub_account_user)
    }

    /// Its state on the dex named `dex`, `""` for the main one.
    #[must_use]
    pub fn on(&self, dex: &str) -> Option<&ClearinghouseState> {
        self.dex_to_clearinghouse_state.iter().find(|(name, _)| name == dex).map(|(_, state)| state)
    }

    /// Its perp account value, summed over the dexes it uses. On HIP-3 dexes that is in the dex's own
    /// collateral. `None` only past what a [`Dec`] counts.
    #[must_use]
    pub fn equity(&self) -> Option<Dec> {
        Dec::checked_sum(self.dex_to_clearinghouse_state.iter().map(|(_, state)| state.margin_summary.account_value))
    }

    /// Its mode, [`Abstraction::Default`] when the venue leaves it out.
    #[must_use]
    pub fn mode(&self) -> Abstraction {
        self.abstraction.clone().unwrap_or(Abstraction::Default)
    }
}

#[cfg(test)]
#[path = "tests/sub_states.rs"]
mod tests;
