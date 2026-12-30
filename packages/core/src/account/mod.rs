//! What an address holds and who may sign for it.
//!
//! - [`holdings`]: perp and spot balances, positions, what an order can draw on, worth, outcome sides.
//! - [`history`]: orders, fills and fees, the ledger, the portfolio.
//! - [`keys`]: signatures, which key may sign what, agents, multi-sig, builder approvals.
//! - [`settings`]: the account mode, subaccounts, referrals, rate limits, display name.

pub mod history;
pub mod holdings;
pub mod keys;
pub mod settings;

pub use crate::utils::sign::{L1Action, UserAction};
pub use history::{
    DailyVolume, FeeSchedule, FeeTiers, FillLiquidation, FrontendOrder, History, MakerTier, OrderKind, OrderLookup,
    OrderRecord, OrderState, Portfolio, Span, StakingDiscount, TwapSliceFill, UserFees, VolumeTier, portfolio,
    portfolio_request, summed,
};
pub use holdings::{
    ActiveAssetData, AssetPosition, Balance, Beside, ClearinghouseState, Collateral, CumFunding, DexState, Direction,
    Keeping, Leverage, MarginSummary, Pays, Position, Prices, Risk, Source, SpotBalance, SpotState, Standing, Surface,
    Usable, Worth, active_asset_data, active_asset_data_request, clearinghouse_state, clearinghouse_state_request,
    combined, payer, spot_state, spot_state_request, standing,
};
pub use keys::{
    ActionKind, Agent, AgentName, ApproveAgent, ApproveBuilderFee, AuthState, BUILDER_MINIMUM, BadAgentName, BadExpiry,
    BadSigners, ConvertToMultiSigUser, Key, MAX_AGENT_VALIDITY_MS, MultiSigSigners, NotReady, Readiness, Refused,
    Reused, Role, SetAuthState, SignError, Signature, Signer, Signers, Why, approved_builders,
    approved_builders_request, auth_state, auth_state_request, builder_readiness, extra_agents, extra_agents_request,
    fresh_agent, max_builder_fee, max_builder_fee_request, may_sign, multi_sig_signers, multi_sig_signers_request,
    readiness, role, role_request, split_valid_until,
};
#[cfg(feature = "slh")]
pub use keys::{CoreSigner, SLH_SECRET_KEY_LEN, SlhKey};
#[cfg(feature = "sign")]
pub use keys::{LocalKey, recover, verify};
pub use settings::{
    Abstraction, AbstractionMode, AccountRef, AgentSetAbstraction, BadCode, BadDisplayName, BadSubAccountName,
    BadWeight, ClaimRewards, CreateSubAccount, EvmUserModify, LONGEST_CODE, LONGEST_DISPLAY_NAME,
    LONGEST_SUB_ACCOUNT_NAME, LegalCheck, RateLimit, Referral, ReferralState, ReferredBy, ReferrerData, ReferrerState,
    RegisterReferrer, ReserveRequestWeight, Restrictions, SetDisplayName, SetReferrer, SpotUser, SubAccount,
    SubAccountModify, SubAccountSpotTransfer, SubAccountStates, SubAccountTransfer, SubRefusal, TokenRewards,
    UserPortfolioMargin, UserSetAbstraction, abstraction, abstraction_request, is_vip, is_vip_request, legal_check,
    legal_check_request, rate_limit, rate_limit_request, referral, referral_request, sub_account_states,
    sub_account_states_request, sub_accounts, sub_accounts_request,
};

#[cfg(test)]
#[path = "tests/vectors.rs"]
mod vectors;

#[cfg(test)]
#[path = "tests/fixtures.rs"]
mod fixtures;
