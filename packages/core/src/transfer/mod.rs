//! Moving money: sends and moves between balances on the venue, USDC in and out through the
//! Arbitrum bridge, which route USDC takes now, spot tokens between HyperCore and HyperEVM, USDC back
//! from HyperEVM through Circle's deposit wallet, and the ERC-20 calls they need.

pub mod bridge;
pub mod erc20;
pub mod evm;
pub mod evm_usdc;
pub mod routing;
pub mod send;

pub use crate::utils::sign::{L1Action, UserAction};
pub use evm::{
    AddressEncoding, Destination, HYPE_SYSTEM, Linked, SendToEvmWithData, is_system_address, system_address,
    system_token,
};
pub use evm_usdc::{CoreBalance, usdc_to_core};
pub use routing::{UsdcRoute, UsdcRouting, usdc_routing, usdc_routing_request};
pub use send::{
    AgentSendAsset, Amount, BadAmount, Balance, Change, Ctx, Effect, EvmContract, HYPE_EVM_DECIMALS, MAX_DECIMALS,
    PERP_DEX, Plan, PreTransferCheck, Refused, SPOT_DEX, SendAsset, SpotOut, SpotSend, SpotToken, UsdClassTransfer,
    UsdSend, WITHDRAW_FEE, Withdraw3, clean_amount, key, pre_transfer_check, pre_transfer_check_request,
};
