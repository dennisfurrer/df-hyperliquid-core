//! `vaultDetails`, `userVaultEquities` and `leadingVaults`. `vaultDetails`
//! writes a few figures as bare JSON floats (`apr`, `maxWithdrawable`); they
//! are read as the digits sent ([`Figure`]), never through an f64.

use crate::account::history::Portfolio;
use crate::client::{ApiError, Transport, info, info_request, user_request};
use crate::utils::{Address, Dec, Figure, Json, Round, USDC_DECIMALS};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};

/// `{"type":"vaultDetails","vaultAddress":..,"user"?:..}`: with `user`, the
/// answer carries that follower's state.
#[must_use]
pub fn vault_details_request(vault: Address, user: Option<Address>) -> String {
    let mut fields = vec![("vaultAddress", Json::String(vault.to_hex()))];
    if let Some(user) = user {
        fields.push(("user", Json::String(user.to_hex())));
    }
    info_request("vaultDetails", &fields)
}

/// `{"type":"userVaultEquities","user":..}`.
#[must_use]
pub fn user_vault_equities_request(user: Address) -> String {
    user_request("userVaultEquities", user)
}

/// `{"type":"leadingVaults","user":..}`.
#[must_use]
pub fn leading_vaults_request(user: Address) -> String {
    user_request("leadingVaults", user)
}

/// `None` for an address that is no vault: the venue answers `null`.
pub async fn vault_details(
    transport: &impl Transport,
    vault: Address,
    user: Option<Address>,
) -> Result<Option<VaultDetails>, ApiError> {
    info(transport, vault_details_request(vault, user)).await
}

/// Every vault `user` has equity in, with when each unlocks.
pub async fn user_vault_equities(transport: &impl Transport, user: Address) -> Result<Vec<VaultEquity>, ApiError> {
    info(transport, user_vault_equities_request(user)).await
}

/// The vaults `user` leads.
pub async fn leading_vaults(transport: &impl Transport, user: Address) -> Result<Vec<LeadingVault>, ApiError> {
    info(transport, leading_vaults_request(user)).await
}

/// One vault, as `vaultDetails` answers it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct VaultDetails {
    /// The vault's name.
    pub name: String,
    /// The vault's address (`vaultAddress`).
    pub vault_address: Address,
    /// The leader's address.
    pub leader: Address,
    /// The leader's description; empty when the venue leaves it out.
    #[serde(default)]
    pub description: String,
    /// What the vault was worth and its profit over each span, as an account's own `portfolio`.
    #[serde(default)]
    pub portfolio: Portfolio,
    /// Yearly, as a fraction.
    #[serde(default)]
    pub apr: Option<Figure>,
    /// The asking follower's state, when `user` was named and follows.
    #[serde(default)]
    pub follower_state: Option<Follower>,
    /// The leader's share of the vault.
    #[serde(default)]
    pub leader_fraction: Option<Figure>,
    /// The leader's cut of followers' profit.
    #[serde(default)]
    pub leader_commission: Option<Figure>,
    /// Every follower, the leader's own row among them.
    #[serde(default)]
    pub followers: Vec<Follower>,
    /// The most the vault can pay out now (`maxDistributable`), in USDC.
    #[serde(default)]
    pub max_distributable: Option<Figure>,
    /// For the asking follower: what may leave now, in USDC.
    #[serde(default)]
    pub max_withdrawable: Option<Figure>,
    /// Whether the vault is closed (`isClosed`).
    #[serde(default)]
    pub is_closed: bool,
    /// Whether it leads strategy vaults (HLP), is one, or neither.
    #[serde(default)]
    pub relationship: Relationship,
    /// Whether the vault takes deposits (`allowDeposits`).
    #[serde(default)]
    pub allow_deposits: bool,
    /// Whether a follower's positions are closed when it withdraws (`alwaysCloseOnWithdraw`).
    #[serde(default)]
    pub always_close_on_withdraw: bool,
}

/// `{"type":"parent","data":{"childAddresses":[..]}}`, `{"type":"child"}` or
/// `{"type":"normal"}`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Relationship {
    /// A vault anyone may follow, led by a person.
    #[default]
    Normal,
    /// Leads the strategy vaults it lists (HLP).
    Parent {
        /// The strategy vaults' addresses (`childAddresses`).
        child_addresses: Vec<Address>,
    },
    /// One of a parent's strategies, led by the parent itself.
    Child,
    /// A type this build does not know, as the venue writes it.
    Other(String),
}

impl<'de> Deserialize<'de> for Relationship {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Said {
            #[serde(rename = "type")]
            kind: String,
            #[serde(default)]
            data: Option<Json>,
        }
        let Said { kind, data } = Said::deserialize(deserializer)?;
        Ok(match kind.as_str() {
            "normal" => Relationship::Normal,
            "child" => Relationship::Child,
            "parent" => {
                let listed = data.as_ref().and_then(|data| data.get("childAddresses")).and_then(Json::as_array);
                let addresses = listed.ok_or_else(|| D::Error::missing_field("childAddresses"))?.iter().map(|child| {
                    let text = child.as_str().ok_or_else(|| D::Error::custom("a child address is text"))?;
                    text.parse::<Address>().map_err(D::Error::custom)
                });
                Relationship::Parent { child_addresses: addresses.collect::<Result<_, _>>()? }
            }
            _ => Relationship::Other(kind),
        })
    }
}

impl VaultDetails {
    /// Whether a deposit would be taken: open, and taking deposits.
    #[must_use]
    pub const fn takes_deposits(&self) -> bool {
        self.allow_deposits && !self.is_closed
    }

    /// What the asking follower may take out at `now_ms`, in USDC cut to
    /// millionths: its `maxWithdrawable` once its lockup has passed, nothing
    /// before, and nothing when no follower was asked about.
    #[must_use]
    pub fn withdrawable_now(&self, now_ms: u64) -> Dec {
        match &self.follower_state {
            Some(follower) if !follower.is_locked(now_ms) => self
                .max_withdrawable
                .as_ref()
                .and_then(Figure::to_dec)
                .map_or(Dec::ZERO, |most| most.round(USDC_DECIMALS, Round::Down).max(Dec::ZERO)),
            _ => Dec::ZERO,
        }
    }
}

/// One follower of a vault.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Follower {
    /// `None` for the leader's own row, which the venue writes as `"user":"Leader"`.
    #[serde(deserialize_with = "follower_user")]
    pub user: Option<Address>,
    /// The follower's equity in the vault, in USDC (`vaultEquity`).
    pub vault_equity: Dec,
    /// Profit and loss, in USDC.
    #[serde(default)]
    pub pnl: Option<Dec>,
    /// Profit and loss over the follower's whole time in the vault, in USDC (`allTimePnl`).
    #[serde(default)]
    pub all_time_pnl: Option<Dec>,
    /// How many days the follower has followed (`daysFollowing`).
    #[serde(default)]
    pub days_following: Option<u64>,
    /// When the follower entered the vault (`vaultEntryTime`), milliseconds.
    #[serde(default)]
    pub vault_entry_time: Option<u64>,
    /// Milliseconds; a withdrawal before it is refused.
    #[serde(default)]
    pub lockup_until: Option<u64>,
}

impl Follower {
    /// Whether a withdrawal at `now_ms` would be refused for the lockup.
    #[must_use]
    pub fn is_locked(&self, now_ms: u64) -> bool {
        self.lockup_until.is_some_and(|until| now_ms < until)
    }
}

/// A follower's `user`: an address, or `Leader` for the leader's own stake.
fn follower_user<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Address>, D::Error> {
    let text = String::deserialize(deserializer)?;
    if text == "Leader" {
        return Ok(None);
    }
    text.parse().map(Some).map_err(serde::de::Error::custom)
}

/// An account's equity in one vault, as `userVaultEquities` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct VaultEquity {
    /// The vault's address (`vaultAddress`).
    pub vault_address: Address,
    /// The account's equity in the vault, in USDC.
    pub equity: Dec,
    /// Milliseconds.
    pub locked_until_timestamp: u64,
}

impl VaultEquity {
    /// Whether a withdrawal at `now_ms` would be refused for the lockup.
    #[must_use]
    pub const fn is_locked(&self, now_ms: u64) -> bool {
        now_ms < self.locked_until_timestamp
    }

    /// What may leave at `now_ms`, in USDC: the equity cut to millionths once
    /// the lockup has passed, nothing before.
    #[must_use]
    pub fn withdrawable(&self, now_ms: u64) -> Dec {
        match self.is_locked(now_ms) {
            true => Dec::ZERO,
            false => self.equity.round(USDC_DECIMALS, Round::Down).max(Dec::ZERO),
        }
    }
}

/// One vault an account leads, as `leadingVaults` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct LeadingVault {
    /// The vault's address.
    pub address: Address,
    /// The vault's name; empty when the venue leaves it out.
    #[serde(default)]
    pub name: String,
}

#[cfg(test)]
#[path = "tests/details.rs"]
mod tests;
