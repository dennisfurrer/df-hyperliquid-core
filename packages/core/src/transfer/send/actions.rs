//! The actions that move money, keys in the `@nktkas/hyperliquid` 0.33.2 order, amounts in normal
//! form, addresses lowercase. The user-signed ones are signed by the account's own wallet only;
//! [`AgentSendAsset`], an L1 action, by an agent for its master.

use crate::account::{ActionKind, Keeping, Signers};
use crate::client::Network;
use crate::transfer::send::amount::Amount;
use crate::utils::sign::{Field, L1Action, Map, NonceKey, UserAction, UserSigned};
use crate::utils::{Address, Dec};

/// A balance as `sendAsset` names it: spot.
pub const SPOT_DEX: &str = "spot";
/// The main perp dex's balance, which `sendAsset` names by the empty string.
pub const PERP_DEX: &str = "";

/// `sendAsset`: any token between any two balances of any two accounts, and the transfer every kind
/// of account takes, a pooled one included, from spot to spot alone ("Unified account only supports
/// sending assets through spot").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendAsset {
    destination: String,
    source_dex: String,
    destination_dex: String,
    token: String,
    amount: Amount,
    from_sub_account: String,
    nonce: u64,
}

impl SendAsset {
    /// User-signed: only the account's own key.
    pub const KEY: Signers = ActionKind::SendAsset.signers();

    /// `token` is `NAME:0x<tokenId>`, as `spotMeta` lists it.
    #[must_use]
    pub fn new(
        destination: Address,
        source_dex: &str,
        destination_dex: &str,
        token: &str,
        amount: Amount,
        nonce: u64,
    ) -> SendAsset {
        SendAsset {
            destination: destination.to_hex(),
            source_dex: source_dex.to_owned(),
            destination_dex: destination_dex.to_owned(),
            token: token.to_owned(),
            amount,
            from_sub_account: String::new(),
            nonce,
        }
    }

    /// USDC from one balance to another: to another account from spot (or,
    /// on a standard account, from the perp balance), or to the account itself
    /// to combine its two balances. USDC's token id is the network's own.
    #[must_use]
    pub fn usdc(
        network: Network,
        destination: Address,
        source_dex: &str,
        destination_dex: &str,
        amount: Amount,
        nonce: u64,
    ) -> SendAsset {
        SendAsset::new(destination, source_dex, destination_dex, network.usdc().wire, amount, nonce)
    }

    /// Sent from one of the account's subaccounts rather than the account.
    #[must_use]
    pub fn from_sub_account(mut self, sub_account: Address) -> SendAsset {
        self.from_sub_account = sub_account.to_hex();
        self
    }

    /// The amount, in normal form.
    #[must_use]
    pub const fn amount(&self) -> &Amount {
        &self.amount
    }
}

impl UserAction for SendAsset {
    fn user_signed(&self) -> UserSigned<'_> {
        UserSigned::new("sendAsset", "HyperliquidTransaction:SendAsset", NonceKey::Nonce, self.nonce)
            .field("destination", Field::String(&self.destination))
            .field("sourceDex", Field::String(&self.source_dex))
            .field("destinationDex", Field::String(&self.destination_dex))
            .field("token", Field::String(&self.token))
            .field("amount", Field::String(self.amount.as_str()))
            .field("fromSubAccount", Field::String(&self.from_sub_account))
    }
}

/// `spotSend`: a spot token to another account. A pooled account refuses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotSend {
    destination: String,
    token: String,
    amount: Amount,
    time: u64,
}

impl SpotSend {
    /// User-signed: only the account's own key.
    pub const KEY: Signers = ActionKind::SpotSend.signers();

    /// `token` (`NAME:0x<tokenId>`) to `destination`, with `time` in milliseconds as its nonce.
    #[must_use]
    pub fn new(destination: Address, token: &str, amount: Amount, time: u64) -> SpotSend {
        SpotSend { destination: destination.to_hex(), token: token.to_owned(), amount, time }
    }
}

impl UserAction for SpotSend {
    fn user_signed(&self) -> UserSigned<'_> {
        UserSigned::new("spotSend", "HyperliquidTransaction:SpotSend", NonceKey::Time, self.time)
            .field("destination", Field::String(&self.destination))
            .field("token", Field::String(&self.token))
            .field("amount", Field::String(self.amount.as_str()))
    }
}

/// `usdSend`: USDC out of the perp balance to another account. A pooled account refuses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsdSend {
    destination: String,
    amount: Amount,
    time: u64,
}

impl UsdSend {
    /// User-signed: only the account's own key.
    pub const KEY: Signers = ActionKind::UsdSend.signers();

    /// USDC to `destination`, with `time` in milliseconds as its nonce.
    #[must_use]
    pub fn new(destination: Address, amount: Amount, time: u64) -> UsdSend {
        UsdSend { destination: destination.to_hex(), amount, time }
    }
}

impl UserAction for UsdSend {
    fn user_signed(&self) -> UserSigned<'_> {
        UserSigned::new("usdSend", "HyperliquidTransaction:UsdSend", NonceKey::Time, self.time)
            .field("destination", Field::String(&self.destination))
            .field("amount", Field::String(self.amount.as_str()))
    }
}

/// `usdClassTransfer`: USDC between the account's own spot and perp balances, or one of its
/// subaccounts'.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsdClassTransfer {
    amount: Amount,
    /// The amount and the subaccount it moves in, as one text.
    for_sub_account: Option<String>,
    to_perp: bool,
    nonce: u64,
}

impl UsdClassTransfer {
    /// User-signed: only the account's own key.
    pub const KEY: Signers = ActionKind::UsdClassTransfer.signers();

    /// USDC to the perp balance when `to_perp`, else to spot, signed at `nonce`.
    #[must_use]
    pub const fn new(amount: Amount, to_perp: bool, nonce: u64) -> UsdClassTransfer {
        UsdClassTransfer { amount, for_sub_account: None, to_perp, nonce }
    }

    /// Between one of the account's subaccounts' own balances rather than the account's. The venue reads
    /// the subaccount after the amount: `"1 subaccount:0x.."`.
    #[must_use]
    pub fn for_sub_account(mut self, sub_account: Address) -> UsdClassTransfer {
        self.for_sub_account = Some(format!("{} subaccount:{}", self.amount.as_str(), sub_account.to_hex()));
        self
    }
}

impl UserAction for UsdClassTransfer {
    fn user_signed(&self) -> UserSigned<'_> {
        let amount = self.for_sub_account.as_deref().unwrap_or_else(|| self.amount.as_str());
        UserSigned::new("usdClassTransfer", "HyperliquidTransaction:UsdClassTransfer", NonceKey::Nonce, self.nonce)
            .field("amount", Field::String(amount))
            .field("toPerp", Field::Bool(self.to_perp))
    }
}

/// What the venue keeps of a withdrawal, in USDC: 1, by the docs and live `withdraw` rows.
pub const WITHDRAW_FEE: Dec = Dec::ONE;

/// `withdraw3`: USDC out of the perp balance to an address on Arbitrum. The venue takes its fee
/// ([`WITHDRAW_FEE`]) out of the amount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Withdraw3 {
    destination: String,
    amount: Amount,
    time: u64,
}

impl Withdraw3 {
    /// User-signed: only the account's own key.
    pub const KEY: Signers = ActionKind::Withdraw3.signers();

    /// USDC to `destination` on Arbitrum, with `time` in milliseconds as its nonce.
    #[must_use]
    pub fn new(destination: Address, amount: Amount, time: u64) -> Withdraw3 {
        Withdraw3 { destination: destination.to_hex(), amount, time }
    }

    /// The amount, in normal form, the venue's fee included.
    #[must_use]
    pub const fn amount(&self) -> &Amount {
        &self.amount
    }
}

impl UserAction for Withdraw3 {
    fn user_signed(&self) -> UserSigned<'_> {
        UserSigned::new("withdraw3", "HyperliquidTransaction:Withdraw", NonceKey::Time, self.time)
            .field("destination", Field::String(&self.destination))
            .field("amount", Field::String(self.amount.as_str()))
    }
}

/// A spot token out of the account: `spotSend` for a separate account, and `sendAsset` from spot
/// to spot for a pooled one (which refuses `spotSend`) or one whose mode is not known (every kind
/// takes it). Either goes to a person, or through a system address to HyperEVM.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SpotOut {
    /// `spotSend`, for an account that keeps spot apart.
    SpotSend(SpotSend),
    /// `sendAsset` from spot to spot, for a pooled account or one whose mode is not known.
    SendAsset(SendAsset),
}

impl SpotOut {
    /// User-signed: only the account's own key.
    pub const KEY: Signers = SpotSend::KEY;

    /// `token` is `NAME:0x<tokenId>`.
    #[must_use]
    pub fn new(destination: Address, token: &str, amount: Amount, keeping: Keeping, nonce: u64) -> SpotOut {
        match keeping {
            Keeping::Apart | Keeping::Native => SpotOut::SpotSend(SpotSend::new(destination, token, amount, nonce)),
            Keeping::Unified | Keeping::Portfolio | Keeping::Unknown => {
                SpotOut::SendAsset(SendAsset::new(destination, SPOT_DEX, SPOT_DEX, token, amount, nonce))
            }
        }
    }
}

impl UserAction for SpotOut {
    fn user_signed(&self) -> UserSigned<'_> {
        match self {
            SpotOut::SpotSend(send) => send.user_signed(),
            SpotOut::SendAsset(send) => send.user_signed(),
        }
    }
}

/// `agentSendAsset`: `sendAsset`'s fields as an L1 action, which an agent signs for its master.
/// It moves between the account's own balances, and to and from its subaccounts; the venue refuses any
/// other destination ("Agent can only send asset to same user or their sub-accounts"). The action
/// carries its nonce and is signed with that same nonce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSendAsset {
    destination: Address,
    from_sub_account: Option<Address>,
    source_dex: String,
    destination_dex: String,
    token: String,
    amount: Amount,
    nonce: u64,
}

impl AgentSendAsset {
    /// L1: an agent the account approved, or the account's own key.
    pub const KEY: Signers = ActionKind::AgentSendAsset.signers();

    /// From `source_dex` to `destination_dex` of `account`, which is also the
    /// destination. `token` is `NAME:0x<tokenId>`.
    #[must_use]
    pub fn new(
        account: Address,
        source_dex: &str,
        destination_dex: &str,
        token: &str,
        amount: Amount,
        nonce: u64,
    ) -> AgentSendAsset {
        AgentSendAsset {
            destination: account,
            from_sub_account: None,
            source_dex: source_dex.to_owned(),
            destination_dex: destination_dex.to_owned(),
            token: token.to_owned(),
            amount,
            nonce,
        }
    }

    /// Between the balances of `sub_account`, one of the account's subaccounts, rather than the
    /// account's own: it becomes both the source and the destination.
    #[must_use]
    pub const fn from_sub_account(mut self, sub_account: Address) -> AgentSendAsset {
        self.from_sub_account = Some(sub_account);
        self.to(sub_account)
    }

    /// To `destination`, one of the account's subaccounts or the account itself.
    #[must_use]
    pub const fn to(mut self, destination: Address) -> AgentSendAsset {
        self.destination = destination;
        self
    }

    /// The nonce inside the action, which is also the one it is signed with.
    #[must_use]
    pub const fn nonce(&self) -> u64 {
        self.nonce
    }

    /// The amount, in normal form.
    #[must_use]
    pub const fn amount(&self) -> &Amount {
        &self.amount
    }
}

impl L1Action for AgentSendAsset {
    fn action(&self) -> Map {
        Map::new()
            .put("type", "agentSendAsset")
            .put("destination", self.destination.to_hex())
            .put("sourceDex", self.source_dex.clone())
            .put("destinationDex", self.destination_dex.clone())
            .put("token", self.token.clone())
            .put("amount", self.amount.as_str().to_owned())
            .put("fromSubAccount", self.from_sub_account.map(|sub| sub.to_hex()).unwrap_or_default())
            .put("nonce", self.nonce)
    }
}

#[cfg(test)]
#[path = "tests/actions.rs"]
mod tests;
