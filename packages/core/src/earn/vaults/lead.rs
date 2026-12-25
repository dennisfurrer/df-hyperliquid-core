//! Leading a vault: `createVault`, `vaultModify` (whether it takes deposits, and whether it closes
//! positions for a withdrawal) and `vaultDistribute` (paying it out, or closing it). The docs name
//! none of them; the shapes are `@nktkas/hyperliquid` 0.33.3's, and testnet's node reads and hashes
//! each as signed here (2026-12-24).

use crate::account::{ActionKind, Signers};
use crate::client::Accepted;
use crate::utils::sign::{L1Action, Map, Value};
use crate::utils::{Address, BadUnits, Dec, USDC_DECIMALS, exact_units};

/// The least a leader puts into a new vault, in USDC.
pub const LEAST_INITIAL_USDC: Dec = Dec::from_int(100);

/// Why the venue would not open a vault.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BadVault {
    /// A name that is not 3 to 50 characters; the name given.
    #[error("a vault's name is 3 to 50 characters, which `{0}` is not")]
    Name(String),
    /// A description that is not 10 to 250 characters; how many it has.
    #[error("a vault's description is 10 to 250 characters, not {0}")]
    Description(usize),
    /// Less than [`LEAST_INITIAL_USDC`]; the amount given.
    #[error("a new vault takes at least {LEAST_INITIAL_USDC} USDC from its leader, not {0}")]
    Initial(Dec),
    /// The amount has more than six decimal places.
    #[error(transparent)]
    Units(#[from] BadUnits),
}

/// `createVault`: `{type, name, description, initialUsd, nonce}`. The venue charges a fee for it on
/// top of the USDC put in: 10000 USDC, by the docs of 2026-12-24. The action carries its nonce and is
/// signed at that same nonce, with [`Client::send_at`](crate::Client::send_at). The answer holds the
/// new vault's address ([`created`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateVault {
    name: String,
    description: String,
    initial_usd: u64,
    nonce: u64,
}

impl CreateVault {
    /// L1, and the account's own key only.
    pub const KEY: Signers = ActionKind::CreateVault.signers();

    /// A vault led by the account that signs, with `usdc` of its own in it: at least
    /// [`LEAST_INITIAL_USDC`]. A name is 3 to 50 characters and a description 10 to 250.
    pub fn new(name: &str, description: &str, usdc: Dec, nonce: u64) -> Result<CreateVault, BadVault> {
        if !(3..=50).contains(&name.chars().count()) {
            return Err(BadVault::Name(name.to_owned()));
        }
        let length = description.chars().count();
        if !(10..=250).contains(&length) {
            return Err(BadVault::Description(length));
        }
        if usdc < LEAST_INITIAL_USDC {
            return Err(BadVault::Initial(usdc));
        }
        let initial_usd = exact_units(usdc, USDC_DECIMALS)?;
        Ok(CreateVault { name: name.to_owned(), description: description.to_owned(), initial_usd, nonce })
    }

    /// The nonce inside the action, which is also the one it is signed with.
    #[must_use]
    pub const fn nonce(&self) -> u64 {
        self.nonce
    }
}

impl L1Action for CreateVault {
    fn action(&self) -> Map {
        Map::new()
            .put("type", "createVault")
            .put("name", self.name.clone())
            .put("description", self.description.clone())
            .put("initialUsd", self.initial_usd)
            .put("nonce", self.nonce)
    }
}

/// The address of the vault a `createVault` made, from the venue's answer to it.
#[must_use]
pub fn created(accepted: &Accepted) -> Option<Address> {
    accepted.data.as_ref()?.as_str()?.parse().ok()
}

/// `vaultModify`: `{type, vaultAddress, allowDeposits, alwaysCloseOnWithdraw}`, `null` for a setting
/// left as it is. Signed by the vault's leader, or an agent of the leader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultModify {
    vault: Address,
    allow_deposits: Option<bool>,
    always_close: Option<bool>,
}

impl VaultModify {
    /// L1: an agent may sign it for its master.
    pub const KEY: Signers = ActionKind::VaultModify.signers();

    /// No change to `vault` yet.
    #[must_use]
    pub const fn new(vault: Address) -> VaultModify {
        VaultModify { vault, allow_deposits: None, always_close: None }
    }

    /// Whether others may put money in.
    #[must_use]
    pub const fn allow_deposits(mut self, allow: bool) -> VaultModify {
        self.allow_deposits = Some(allow);
        self
    }

    /// Whether every withdrawal closes its share of the vault's positions.
    #[must_use]
    pub const fn always_close_on_withdraw(mut self, close: bool) -> VaultModify {
        self.always_close = Some(close);
        self
    }
}

impl L1Action for VaultModify {
    fn action(&self) -> Map {
        let setting = |value: Option<bool>| value.map_or(Value::Nil, Value::from);
        Map::new()
            .put("type", "vaultModify")
            .put("vaultAddress", self.vault.to_hex())
            .put("allowDeposits", setting(self.allow_deposits))
            .put("alwaysCloseOnWithdraw", setting(self.always_close))
    }
}

/// `vaultDistribute`: `{type, vaultAddress, usd}`, `usd` in millionths. Signed by the vault's leader,
/// or an agent of the leader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultDistribute {
    vault: Address,
    usd: u64,
}

impl VaultDistribute {
    /// L1: an agent may sign it for its master.
    pub const KEY: Signers = ActionKind::VaultDistribute.signers();

    /// Pays `usdc` out of `vault` to everyone in it, by their shares, the leader included.
    pub fn new(vault: Address, usdc: Dec) -> Result<VaultDistribute, BadUnits> {
        Ok(VaultDistribute { vault, usd: exact_units(usdc, USDC_DECIMALS)? })
    }

    /// Closes `vault` and pays everyone out: sent as an amount of 0. Its positions must be closed
    /// first.
    #[must_use]
    pub const fn close(vault: Address) -> VaultDistribute {
        VaultDistribute { vault, usd: 0 }
    }

    /// Whether it closes the vault.
    #[must_use]
    pub const fn closes(&self) -> bool {
        self.usd == 0
    }
}

impl L1Action for VaultDistribute {
    fn action(&self) -> Map {
        Map::new().put("type", "vaultDistribute").put("vaultAddress", self.vault.to_hex()).put("usd", self.usd)
    }
}

#[cfg(test)]
#[path = "tests/lead.rs"]
mod tests;
