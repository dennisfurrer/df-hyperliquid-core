//! Who may sign what, per action kind: the account's own (main) key only, or an agent too.
//! User-signed actions, subaccount actions, opening a vault and HIP-4 splits and merges take the main
//! key; an agent signs the other L1 actions for its master.

use std::fmt;

/// An action, by the `type` the venue knows it as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum ActionKind {
    /// `order`: place orders.
    Order,
    /// `cancel`: cancel orders by order id.
    Cancel,
    /// `cancelByCloid`: cancel orders by client id.
    CancelByCloid,
    /// `modify`: change one resting order.
    Modify,
    /// `batchModify`: change several resting orders.
    BatchModify,
    /// `twapOrder`: start a TWAP.
    TwapOrder,
    /// `twapCancel`: stop a TWAP.
    TwapCancel,
    /// `updateLeverage`: set a coin's leverage and margin mode.
    UpdateLeverage,
    /// `updateIsolatedMargin`: add or remove an isolated position's margin.
    UpdateIsolatedMargin,
    /// `scheduleCancel`: set or clear the dead man's switch.
    ScheduleCancel,
    /// `noop`: spend a nonce and do nothing.
    Noop,
    /// `agentSetAbstraction`: an agent setting the account's mode.
    AgentSetAbstraction,
    /// `agentSendAsset`: an agent moving the account's money between its own balances.
    AgentSendAsset,
    /// `setReferrer`: take a referral code.
    SetReferrer,
    /// `createSubAccount`: make a subaccount.
    CreateSubAccount,
    /// `subAccountTransfer`: USDC between a master and a subaccount.
    SubAccountTransfer,
    /// `subAccountSpotTransfer`: a spot token between a master and a subaccount.
    SubAccountSpotTransfer,
    /// `vaultTransfer`: deposit into or withdraw from a vault.
    VaultTransfer,
    /// `borrowLend`: supply, withdraw, borrow or repay on a lending reserve.
    BorrowLend,
    /// `userOutcome`: split, merge or negate HIP-4 outcome sides.
    UserOutcome,
    /// `usdClassTransfer`: USDC between the account's spot and perp balances.
    UsdClassTransfer,
    /// `usdSend`: USDC to another account's perp balance.
    UsdSend,
    /// `spotSend`: a spot token to another account.
    SpotSend,
    /// `sendAsset`: a token between balances and accounts.
    SendAsset,
    /// `withdraw3`: USDC out to Arbitrum.
    Withdraw3,
    /// `cDeposit`: HYPE from spot into staking.
    CDeposit,
    /// `cWithdraw`: HYPE from staking back to spot.
    CWithdraw,
    /// `tokenDelegate`: delegate or undelegate staked HYPE.
    TokenDelegate,
    /// `approveAgent`: approve an agent key.
    ApproveAgent,
    /// `approveBuilderFee`: let a builder charge up to a fee.
    ApproveBuilderFee,
    /// `userSetAbstraction`: set the account's mode.
    UserSetAbstraction,
    /// `trailingStop`: place a trailing stop.
    TrailingStop,
    /// `cDeposit2`: `cDeposit` as an L1 action, which an agent may sign.
    CDeposit2,
    /// `claimRewards`: claim referral or builder rewards.
    ClaimRewards,
    /// `reserveRequestWeight`: buy more request weight.
    ReserveRequestWeight,
    /// `hip3LiquidatorTransfer`: a HIP-3 dex's quote token into or out of its backstop liquidator.
    Hip3LiquidatorTransfer,
    /// `sendToEvmWithData`: a token to HyperEVM with calldata.
    SendToEvmWithData,
    /// `convertToMultiSigUser`: make the account multi-sig, change its signers, or turn it back.
    ConvertToMultiSigUser,
    /// `topUpIsolatedOnlyMargin`: add margin to bring an isolated position to a leverage.
    TopUpIsolatedOnlyMargin,
    /// `subAccountModify`: rename a subaccount.
    SubAccountModify,
    /// `setDisplayName`: set the name the leaderboard shows.
    SetDisplayName,
    /// `registerReferrer`: make a referral code.
    RegisterReferrer,
    /// `spotUser`: opt out of spot dusting, or back in.
    SpotUser,
    /// `evmUserModify`: send HyperEVM transactions to big blocks or small ones.
    EvmUserModify,
    /// `gossipPriorityBid`: bid for an IP address to be sent data first.
    GossipPriorityBid,
    /// `createVault`: open a vault.
    CreateVault,
    /// `vaultModify`: change a vault's settings.
    VaultModify,
    /// `vaultDistribute`: pay a vault out to its followers, or close it.
    VaultDistribute,
    /// `linkStakingUser`: link a staking account and a trading account for the fee discount.
    LinkStakingUser,
    /// `stakingLinkDisableTradingUser`: lock a linked trading account for good.
    StakingLinkDisableTradingUser,
    /// `userPortfolioMargin`: turn portfolio margin on or off.
    UserPortfolioMargin,
    /// `setAuthState`: set, replace or clear the address's SLH-DSA key. `/core` only.
    SetAuthState,
}

/// Which key signs: the one in hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Key {
    /// The account's own wallet.
    Main,
    /// An agent the account approved.
    Agent,
}

/// Who may sign one kind of action. [`ActionKind::why`] says why an action
/// takes the main key alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Signers {
    /// The account's own key only.
    Main,
    /// The account's own key, or an agent for its master.
    Either,
}

impl Signers {
    /// Whether an agent's signature is taken.
    #[must_use]
    pub const fn takes_agent(self) -> bool {
        matches!(self, Signers::Either)
    }
}

/// Why an action takes the main key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Why {
    /// User-signed: the signature recovers to the agent, which holds nothing.
    UserSigned,
    /// An agent's would open or drain the wrong account.
    WrongAccount,
    /// It sets a key for the address that signs it, so an agent's would set the agent's key.
    SignersOwnKey,
}

impl Why {
    /// A plain sentence saying why, for an error message.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Why::UserSigned => "an agent's signature recovers to the agent, which holds nothing",
            Why::WrongAccount => "an agent's would open or drain the wrong account",
            Why::SignersOwnKey => {
                "it sets a key for the address that signs it, so an agent's would set the agent's key"
            }
        }
    }
}

/// An action the key in hand may not sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{kind} is signed by the account's own key: {}", why.words())]
#[non_exhaustive]
pub struct Refused {
    /// The action refused.
    pub kind: ActionKind,
    /// Why only the account's own key may sign it.
    pub why: Why,
}

/// Whether `key` may sign `kind`, refused before anything is signed.
pub fn may_sign(kind: ActionKind, key: Key) -> Result<(), Refused> {
    match (kind.why(), key) {
        (Some(why), Key::Agent) => Err(Refused { kind, why }),
        _ => Ok(()),
    }
}

/// Every kind, in declaration order.
const EVERY: &[ActionKind] = &[
    ActionKind::Order,
    ActionKind::Cancel,
    ActionKind::CancelByCloid,
    ActionKind::Modify,
    ActionKind::BatchModify,
    ActionKind::TwapOrder,
    ActionKind::TwapCancel,
    ActionKind::UpdateLeverage,
    ActionKind::UpdateIsolatedMargin,
    ActionKind::ScheduleCancel,
    ActionKind::Noop,
    ActionKind::AgentSetAbstraction,
    ActionKind::AgentSendAsset,
    ActionKind::SetReferrer,
    ActionKind::CreateSubAccount,
    ActionKind::SubAccountTransfer,
    ActionKind::SubAccountSpotTransfer,
    ActionKind::VaultTransfer,
    ActionKind::BorrowLend,
    ActionKind::UserOutcome,
    ActionKind::UsdClassTransfer,
    ActionKind::UsdSend,
    ActionKind::SpotSend,
    ActionKind::SendAsset,
    ActionKind::Withdraw3,
    ActionKind::CDeposit,
    ActionKind::CWithdraw,
    ActionKind::TokenDelegate,
    ActionKind::ApproveAgent,
    ActionKind::ApproveBuilderFee,
    ActionKind::UserSetAbstraction,
    ActionKind::TrailingStop,
    ActionKind::CDeposit2,
    ActionKind::ClaimRewards,
    ActionKind::ReserveRequestWeight,
    ActionKind::Hip3LiquidatorTransfer,
    ActionKind::SendToEvmWithData,
    ActionKind::ConvertToMultiSigUser,
    ActionKind::TopUpIsolatedOnlyMargin,
    ActionKind::SubAccountModify,
    ActionKind::SetDisplayName,
    ActionKind::RegisterReferrer,
    ActionKind::SpotUser,
    ActionKind::EvmUserModify,
    ActionKind::GossipPriorityBid,
    ActionKind::CreateVault,
    ActionKind::VaultModify,
    ActionKind::VaultDistribute,
    ActionKind::LinkStakingUser,
    ActionKind::StakingLinkDisableTradingUser,
    ActionKind::UserPortfolioMargin,
    ActionKind::SetAuthState,
];

impl ActionKind {
    /// The first 38 kinds. [`ActionKind::all`] lists every one.
    #[deprecated(since = "1.1.0", note = "an array's length is fixed until 2.0; `ActionKind::all()` lists every kind")]
    pub const ALL: [ActionKind; 38] = [
        ActionKind::Order,
        ActionKind::Cancel,
        ActionKind::CancelByCloid,
        ActionKind::Modify,
        ActionKind::BatchModify,
        ActionKind::TwapOrder,
        ActionKind::TwapCancel,
        ActionKind::UpdateLeverage,
        ActionKind::UpdateIsolatedMargin,
        ActionKind::ScheduleCancel,
        ActionKind::Noop,
        ActionKind::AgentSetAbstraction,
        ActionKind::AgentSendAsset,
        ActionKind::SetReferrer,
        ActionKind::CreateSubAccount,
        ActionKind::SubAccountTransfer,
        ActionKind::SubAccountSpotTransfer,
        ActionKind::VaultTransfer,
        ActionKind::BorrowLend,
        ActionKind::UserOutcome,
        ActionKind::UsdClassTransfer,
        ActionKind::UsdSend,
        ActionKind::SpotSend,
        ActionKind::SendAsset,
        ActionKind::Withdraw3,
        ActionKind::CDeposit,
        ActionKind::CWithdraw,
        ActionKind::TokenDelegate,
        ActionKind::ApproveAgent,
        ActionKind::ApproveBuilderFee,
        ActionKind::UserSetAbstraction,
        ActionKind::TrailingStop,
        ActionKind::CDeposit2,
        ActionKind::ClaimRewards,
        ActionKind::ReserveRequestWeight,
        ActionKind::Hip3LiquidatorTransfer,
        ActionKind::SendToEvmWithData,
        ActionKind::ConvertToMultiSigUser,
    ];

    /// Every action kind, in declaration order.
    #[must_use]
    pub const fn all() -> &'static [ActionKind] {
        EVERY
    }

    /// The action's `type`.
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            ActionKind::Order => "order",
            ActionKind::Cancel => "cancel",
            ActionKind::CancelByCloid => "cancelByCloid",
            ActionKind::Modify => "modify",
            ActionKind::BatchModify => "batchModify",
            ActionKind::TwapOrder => "twapOrder",
            ActionKind::TwapCancel => "twapCancel",
            ActionKind::UpdateLeverage => "updateLeverage",
            ActionKind::UpdateIsolatedMargin => "updateIsolatedMargin",
            ActionKind::ScheduleCancel => "scheduleCancel",
            ActionKind::Noop => "noop",
            ActionKind::AgentSetAbstraction => "agentSetAbstraction",
            ActionKind::AgentSendAsset => "agentSendAsset",
            ActionKind::SetReferrer => "setReferrer",
            ActionKind::CreateSubAccount => "createSubAccount",
            ActionKind::SubAccountTransfer => "subAccountTransfer",
            ActionKind::SubAccountSpotTransfer => "subAccountSpotTransfer",
            ActionKind::VaultTransfer => "vaultTransfer",
            ActionKind::BorrowLend => "borrowLend",
            ActionKind::UserOutcome => "userOutcome",
            ActionKind::UsdClassTransfer => "usdClassTransfer",
            ActionKind::UsdSend => "usdSend",
            ActionKind::SpotSend => "spotSend",
            ActionKind::SendAsset => "sendAsset",
            ActionKind::Withdraw3 => "withdraw3",
            ActionKind::CDeposit => "cDeposit",
            ActionKind::CWithdraw => "cWithdraw",
            ActionKind::TokenDelegate => "tokenDelegate",
            ActionKind::ApproveAgent => "approveAgent",
            ActionKind::ApproveBuilderFee => "approveBuilderFee",
            ActionKind::UserSetAbstraction => "userSetAbstraction",
            ActionKind::TrailingStop => "trailingStop",
            ActionKind::CDeposit2 => "cDeposit2",
            ActionKind::ClaimRewards => "claimRewards",
            ActionKind::ReserveRequestWeight => "reserveRequestWeight",
            ActionKind::Hip3LiquidatorTransfer => "hip3LiquidatorTransfer",
            ActionKind::SendToEvmWithData => "sendToEvmWithData",
            ActionKind::ConvertToMultiSigUser => "convertToMultiSigUser",
            ActionKind::TopUpIsolatedOnlyMargin => "topUpIsolatedOnlyMargin",
            ActionKind::SubAccountModify => "subAccountModify",
            ActionKind::SetDisplayName => "setDisplayName",
            ActionKind::RegisterReferrer => "registerReferrer",
            ActionKind::SpotUser => "spotUser",
            ActionKind::EvmUserModify => "evmUserModify",
            ActionKind::GossipPriorityBid => "gossipPriorityBid",
            ActionKind::CreateVault => "createVault",
            ActionKind::VaultModify => "vaultModify",
            ActionKind::VaultDistribute => "vaultDistribute",
            ActionKind::LinkStakingUser => "linkStakingUser",
            ActionKind::StakingLinkDisableTradingUser => "stakingLinkDisableTradingUser",
            ActionKind::UserPortfolioMargin => "userPortfolioMargin",
            ActionKind::SetAuthState => "setAuthState",
        }
    }

    /// From the action's `type`, spelled as the venue spells it.
    #[must_use]
    pub fn from_wire(text: &str) -> Option<ActionKind> {
        ActionKind::all().iter().copied().find(|kind| kind.wire() == text)
    }

    /// EIP-712 typed data the account's own wallet signs, rather than an L1
    /// action through the phantom agent.
    #[must_use]
    pub const fn is_user_signed(self) -> bool {
        matches!(
            self,
            ActionKind::UsdClassTransfer
                | ActionKind::UsdSend
                | ActionKind::SpotSend
                | ActionKind::SendAsset
                | ActionKind::Withdraw3
                | ActionKind::CDeposit
                | ActionKind::CWithdraw
                | ActionKind::TokenDelegate
                | ActionKind::ApproveAgent
                | ActionKind::ApproveBuilderFee
                | ActionKind::UserSetAbstraction
                | ActionKind::SendToEvmWithData
                | ActionKind::ConvertToMultiSigUser
                | ActionKind::LinkStakingUser
                | ActionKind::StakingLinkDisableTradingUser
                | ActionKind::UserPortfolioMargin
        )
    }

    /// Who may sign it: the main key alone when [`ActionKind::why`] gives a reason, else either
    /// key.
    #[must_use]
    pub const fn signers(self) -> Signers {
        match self.why() {
            Some(_) => Signers::Main,
            None => Signers::Either,
        }
    }

    /// Why only the account's own key may sign it; `None` when an agent may.
    #[must_use]
    pub const fn why(self) -> Option<Why> {
        if self.is_user_signed() {
            return Some(Why::UserSigned);
        }
        match self {
            ActionKind::CreateSubAccount
            | ActionKind::SubAccountTransfer
            | ActionKind::SubAccountSpotTransfer
            | ActionKind::SubAccountModify
            | ActionKind::CreateVault
            | ActionKind::UserOutcome => Some(Why::WrongAccount),
            ActionKind::SetAuthState => Some(Why::SignersOwnKey),
            _ => None,
        }
    }
}

impl fmt::Display for ActionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.wire())
    }
}

#[cfg(test)]
#[path = "tests/signers.rs"]
mod tests;
