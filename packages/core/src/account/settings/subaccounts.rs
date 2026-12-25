//! Subaccounts: `createSubAccount`, `subAccountModify` (a new name), `subAccountTransfer` (perp USDC),
//! `subAccountSpotTransfer` (any spot token) and the `subAccounts` read. A subaccount is a user of its
//! own with no key: it is read at its own address, and the master's key or agent trades with it as
//! `vaultAddress`. A unified master funds one with
//! [`SendAsset`](crate::transfer::SendAsset) from spot to spot instead: the venue disables the two
//! transfers here for it. Its state on every dex is
//! [`sub_account_states`](crate::account::settings::sub_account_states).

use std::fmt;

use crate::account::holdings::perps::ClearinghouseState;
use crate::account::holdings::spot::SpotState;
use crate::account::keys::signers::{ActionKind, Signers};
use crate::client::{ApiError, Transport, info, user_request};
use crate::utils::sign::{L1Action, Map};
use crate::utils::{Address, AssetKind, BadUnits, Dec, USDC_DECIMALS, exact_units};
use serde::Deserialize;

/// Whose account an action or a read is about: the master's own, or one of
/// its subaccounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AccountRef {
    /// The account whose key, or whose agent, signs.
    pub owner: Address,
    /// The subaccount acted for, if any.
    pub sub: Option<Address>,
}

/// What a subaccount does not do, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SubRefusal {
    /// No longer given: a subaccount places spot orders, as `vaultAddress`.
    #[deprecated(since = "1.1.0", note = "a subaccount's spot orders are not refused")]
    #[error("a subaccount places no spot orders here")]
    Spot,
    /// No longer given: a subaccount places HIP-4 orders and splits and merges, as `vaultAddress`.
    #[deprecated(since = "1.1.0", note = "a subaccount's HIP-4 orders, splits and merges are not refused")]
    #[error("a subaccount places no HIP-4 orders and splits or merges nothing here")]
    Outcome,
    /// No longer given: a subaccount trades on every market.
    #[deprecated(since = "1.1.0", note = "a subaccount's orders are not refused by their market")]
    #[error("a subaccount's order names its market, since its spot and HIP-4 orders are refused")]
    MarketUnknown,
    /// A move of its money by `usdClassTransfer`, `sendAsset` or `agentSendAsset`. Each moves the
    /// signer's own unless the action names the subaccount, which the plans of
    /// [`transfer::Ctx`](crate::transfer::Ctx) do not: build the action and name it, with
    /// [`UsdClassTransfer::for_sub_account`](crate::transfer::UsdClassTransfer::for_sub_account),
    /// [`SendAsset::from_sub_account`](crate::transfer::SendAsset::from_sub_account) or, for an agent,
    /// [`AgentSendAsset::from_sub_account`](crate::transfer::AgentSendAsset::from_sub_account).
    #[error("a subaccount's money is moved by an action that names the subaccount; this one moves its master's")]
    LedgerMove,
    /// An approval: `approveAgent` or `approveBuilderFee`.
    #[error("a subaccount approves nothing: its master's agent signs for it")]
    Approval,
    /// No longer given: a subaccount schedules its cancel, as `vaultAddress`.
    #[deprecated(since = "1.1.0", note = "a subaccount's `scheduleCancel` is not refused")]
    #[error("a subaccount schedules no cancel here")]
    ScheduleCancel,
    /// Opening a subaccount, and moving money in and out of one, is the
    /// master's own business.
    #[error("only the master opens subaccounts and moves money in and out of them")]
    MastersOwn,
    /// User-signed: it would need the subaccount's own key, which there is not.
    #[error("a subaccount has no key of its own to sign this")]
    NoKey,
}

impl AccountRef {
    /// The master's own account.
    #[must_use]
    pub const fn own(owner: Address) -> AccountRef {
        AccountRef { owner, sub: None }
    }

    /// One of `owner`'s subaccounts.
    #[must_use]
    pub const fn sub(owner: Address, sub: Address) -> AccountRef {
        AccountRef { owner, sub: Some(sub) }
    }

    /// Whether it acts for a subaccount.
    #[must_use]
    pub const fn is_sub(&self) -> bool {
        self.sub.is_some()
    }

    /// Where its states, mode, fees and limits are read: the subaccount's
    /// own address for one.
    #[must_use]
    pub fn read_at(&self) -> Address {
        self.sub.unwrap_or(self.owner)
    }

    /// The `vaultAddress` an L1 action names: the subaccount it acts for.
    #[must_use]
    pub const fn vault_address(&self) -> Option<Address> {
        self.sub
    }

    /// The account whose key, or whose agent, signs.
    #[must_use]
    pub const fn signs_for(&self) -> Address {
        self.owner
    }

    /// Why this account does not do `kind`, or `None` when it may. An L1 action is done for a
    /// subaccount by posting it with [`AccountRef::vault_address`], as the exchange endpoint docs say of
    /// every one of them; `userSetAbstraction` names it as its `user`. Moving its money is refused, since
    /// an action built as for the master moves the master's ([`SubRefusal::LedgerMove`]). `market` changes
    /// nothing: a subaccount trades perps, spot and outcomes. The master's own account refuses nothing here.
    #[must_use]
    pub fn refuses(&self, kind: ActionKind, market: Option<AssetKind>) -> Option<SubRefusal> {
        let _ = market;
        self.sub?;
        match kind {
            ActionKind::ApproveAgent | ActionKind::ApproveBuilderFee => Some(SubRefusal::Approval),
            ActionKind::CreateSubAccount
            | ActionKind::SubAccountModify
            | ActionKind::SubAccountTransfer
            | ActionKind::SubAccountSpotTransfer => Some(SubRefusal::MastersOwn),
            ActionKind::UsdClassTransfer | ActionKind::SendAsset | ActionKind::AgentSendAsset => {
                Some(SubRefusal::LedgerMove)
            }
            // The docs: `userSetAbstraction`'s user "can be a sub-account of the user".
            ActionKind::UserSetAbstraction => None,
            user_signed if user_signed.is_user_signed() => Some(SubRefusal::NoKey),
            _ => None,
        }
    }
}

impl fmt::Display for AccountRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.sub {
            Some(sub) => write!(f, "{sub} (a subaccount of {})", self.owner),
            None => write!(f, "{}", self.owner),
        }
    }
}

/// `createSubAccount`: `{type, name}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateSubAccount {
    name: String,
}

impl CreateSubAccount {
    /// A subaccount named `name`.
    #[must_use]
    pub fn new(name: &str) -> CreateSubAccount {
        CreateSubAccount { name: name.to_owned() }
    }
}

impl L1Action for CreateSubAccount {
    fn action(&self) -> Map {
        Map::new().put("type", "createSubAccount").put("name", self.name.clone())
    }
}

/// The longest name a subaccount takes, as `@nktkas/hyperliquid` 0.33.3 bounds it.
pub const LONGEST_SUB_ACCOUNT_NAME: usize = 16;

/// A name [`SubAccountModify::rename`] refused, kept as given.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a subaccount's name is 1 to {LONGEST_SUB_ACCOUNT_NAME} characters, which `{0}` is not")]
pub struct BadSubAccountName(pub String);

/// `subAccountModify`: `{type, subAccountUser, name}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubAccountModify {
    sub_account: Address,
    name: String,
}

impl SubAccountModify {
    /// L1, and the master's own key only.
    pub const KEY: Signers = ActionKind::SubAccountModify.signers();

    /// Names `sub_account` `name`: 1 to [`LONGEST_SUB_ACCOUNT_NAME`] characters.
    pub fn rename(sub_account: Address, name: &str) -> Result<SubAccountModify, BadSubAccountName> {
        match (1..=LONGEST_SUB_ACCOUNT_NAME).contains(&name.chars().count()) {
            true => Ok(SubAccountModify { sub_account, name: name.to_owned() }),
            false => Err(BadSubAccountName(name.to_owned())),
        }
    }
}

impl L1Action for SubAccountModify {
    fn action(&self) -> Map {
        Map::new()
            .put("type", "subAccountModify")
            .put("subAccountUser", self.sub_account.to_hex())
            .put("name", self.name.clone())
    }
}

/// `subAccountTransfer`: perp USDC between the master and a subaccount,
/// `usd` in millionths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubAccountTransfer {
    sub_account: Address,
    is_deposit: bool,
    usd: u64,
}

impl SubAccountTransfer {
    /// Into the subaccount, at most six places: refused rather than rounded
    /// when finer.
    pub fn deposit(sub_account: Address, usdc: Dec) -> Result<SubAccountTransfer, BadUnits> {
        Ok(SubAccountTransfer { sub_account, is_deposit: true, usd: exact_units(usdc, USDC_DECIMALS)? })
    }

    /// Back to the master.
    pub fn withdraw(sub_account: Address, usdc: Dec) -> Result<SubAccountTransfer, BadUnits> {
        Ok(SubAccountTransfer { sub_account, is_deposit: false, usd: exact_units(usdc, USDC_DECIMALS)? })
    }

    /// From a count of millionths already made.
    #[must_use]
    pub const fn from_micros(sub_account: Address, is_deposit: bool, usd: u64) -> SubAccountTransfer {
        SubAccountTransfer { sub_account, is_deposit, usd }
    }
}

impl L1Action for SubAccountTransfer {
    fn action(&self) -> Map {
        Map::new()
            .put("type", "subAccountTransfer")
            .put("subAccountUser", self.sub_account.to_hex())
            .put("isDeposit", self.is_deposit)
            .put("usd", self.usd)
    }
}

/// `subAccountSpotTransfer`: a spot token between the master and a
/// subaccount. `token` is `NAME:0x<tokenId>`; the amount goes as a decimal
/// with no trailing zeros.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubAccountSpotTransfer {
    sub_account: Address,
    is_deposit: bool,
    token: String,
    amount: Dec,
}

impl SubAccountSpotTransfer {
    /// `amount` of `token` (`NAME:0x<tokenId>`) into the subaccount when `is_deposit`, else back to
    /// the master; refused unless positive.
    pub fn new(
        sub_account: Address,
        is_deposit: bool,
        token: &str,
        amount: Dec,
    ) -> Result<SubAccountSpotTransfer, BadUnits> {
        if !amount.is_positive() {
            return Err(BadUnits::NotPositive(amount));
        }
        Ok(SubAccountSpotTransfer { sub_account, is_deposit, token: token.to_owned(), amount })
    }
}

impl L1Action for SubAccountSpotTransfer {
    fn action(&self) -> Map {
        Map::new()
            .put("type", "subAccountSpotTransfer")
            .put("subAccountUser", self.sub_account.to_hex())
            .put("isDeposit", self.is_deposit)
            .put("token", self.token.clone())
            .put("amount", self.amount.to_wire())
    }
}

/// `{"type":"subAccounts","user":<master>}`.
#[must_use]
pub fn sub_accounts_request(master: Address) -> String {
    user_request("subAccounts", master)
}

/// A master's subaccounts. The venue answers `null`, not `[]`, for none.
pub async fn sub_accounts(transport: &impl Transport, master: Address) -> Result<Vec<SubAccount>, ApiError> {
    let subs: Option<Vec<SubAccount>> = info(transport, sub_accounts_request(master)).await?;
    Ok(subs.unwrap_or_default())
}

/// One subaccount with its states. A subaccount is a user in its own right,
/// so its figures are never added to its master's.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SubAccount {
    /// The subaccount's name; empty when the venue leaves it out.
    #[serde(default)]
    pub name: String,
    /// The subaccount's address (`subAccountUser`).
    pub sub_account_user: Address,
    /// The master's address.
    pub master: Address,
    /// Its main dex's clearinghouse state (`clearinghouseState`); `None` when not sent.
    #[serde(default)]
    pub clearinghouse_state: Option<ClearinghouseState>,
    /// Its spot balances (`spotState`); `None` when not sent.
    #[serde(default)]
    pub spot_state: Option<SpotState>,
}

impl SubAccount {
    /// Acting for it, as its master.
    #[must_use]
    pub const fn account(&self) -> AccountRef {
        AccountRef::sub(self.master, self.sub_account_user)
    }

    /// Its main dex's account value; nothing when it has no state.
    #[must_use]
    pub fn equity(&self) -> Dec {
        self.clearinghouse_state.as_ref().map_or(Dec::ZERO, |state| state.margin_summary.account_value)
    }

    /// Its main dex's positions' notional (`totalNtlPos`); nothing when it has no state.
    #[must_use]
    pub fn notional(&self) -> Dec {
        self.clearinghouse_state.as_ref().map_or(Dec::ZERO, |state| state.margin_summary.total_ntl_pos)
    }

    /// What can leave its main dex's balance now (`withdrawable`); nothing when it has no state.
    #[must_use]
    pub fn withdrawable(&self) -> Dec {
        self.clearinghouse_state.as_ref().map_or(Dec::ZERO, |state| state.withdrawable)
    }

    /// Positions held on its main dex, a flat leg left out.
    #[must_use]
    pub fn positions(&self) -> usize {
        self.clearinghouse_state.as_ref().map_or(0, |state| state.positions().count())
    }

    /// Spot USDC's total.
    #[must_use]
    pub fn spot_usdc(&self) -> Dec {
        self.spot_state.as_ref().and_then(SpotState::usdc).map_or(Dec::ZERO, |usdc| usdc.total)
    }
}

#[cfg(test)]
#[path = "tests/subaccounts.rs"]
mod tests;
