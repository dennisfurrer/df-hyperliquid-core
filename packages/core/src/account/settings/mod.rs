//! How an account is set up: its mode and changing it, portfolio margin, its subaccounts, its
//! referrer, its own code and its referral rewards, what it may still send and buying more, the name
//! it shows, whether its spot dust is sold, which HyperEVM blocks take its transactions, and what the
//! venue's interface holds back from it.

pub mod access;
pub mod display_name;
pub mod dusting;
pub mod evm_blocks;
pub mod limits;
pub mod mode;
pub mod portfolio_margin;
pub mod referral;
pub mod sub_states;
pub mod subaccounts;

pub use access::{LegalCheck, Restrictions, is_vip, is_vip_request, legal_check, legal_check_request};
pub use display_name::{BadDisplayName, LONGEST_DISPLAY_NAME, SetDisplayName};
pub use dusting::SpotUser;
pub use evm_blocks::EvmUserModify;
pub use limits::{
    BadWeight, INITIAL_REQUESTS, MOST_OPEN_ORDERS, MOST_RESERVED_WEIGHT, OPEN_ORDERS, RESERVED_REQUEST_COST, RateLimit,
    ReserveRequestWeight, THROTTLED_EVERY_MS, VOLUME_PER_OPEN_ORDER, address_requests, open_order_cap, rate_limit,
    rate_limit_request, surplus_cost, volume_for,
};
pub use mode::{
    Abstraction, AbstractionMode, AgentSetAbstraction, UserSetAbstraction, abstraction, abstraction_request,
};
pub use portfolio_margin::UserPortfolioMargin;
pub use referral::{
    BadCode, ClaimRewards, LONGEST_CODE, Referral, ReferralState, ReferredBy, ReferrerData, ReferrerState,
    RegisterReferrer, SetReferrer, TokenRewards, referral, referral_request,
};
pub use sub_states::{SubAccountStates, sub_account_states, sub_account_states_request};
pub use subaccounts::{
    AccountRef, BadSubAccountName, CreateSubAccount, LONGEST_SUB_ACCOUNT_NAME, SubAccount, SubAccountModify,
    SubAccountSpotTransfer, SubAccountTransfer, SubRefusal, sub_accounts, sub_accounts_request,
};
