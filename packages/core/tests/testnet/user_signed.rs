//! Every action a user signs under its network's own chain, built by its typed constructor, in each form
//! that goes on the wire differently.

use df_hyperliquid_core::Network;
use df_hyperliquid_core::account::{
    AbstractionMode, ApproveAgent, ApproveBuilderFee, ConvertToMultiSigUser, UserPortfolioMargin, UserSetAbstraction,
};
use df_hyperliquid_core::earn::staking::{
    CDeposit, CWithdraw, LinkStakingUser, StakingLinkDisableTradingUser, TokenDelegate,
};
use df_hyperliquid_core::trade::BuilderFee;
use df_hyperliquid_core::transfer::{
    Amount, Destination, PERP_DEX, SPOT_DEX, SendAsset, SendToEvmWithData, SpotSend, UsdClassTransfer, UsdSend,
    Withdraw3,
};
use df_hyperliquid_core::utils::Address;
use df_hyperliquid_core::utils::sign::UserAction;

/// Each for `me` on testnet, the first at the nonce `from` and each next one a millisecond on: the node
/// refuses a nonce it has seen from a key, whether or not the key has an account.
pub fn every(me: Address, from: u64) -> Vec<Box<dyn UserAction>> {
    let other: Address = "0x0d1d9635d0640821d15e323ac8adadfa9c111414".parse().unwrap();
    let usdc = Network::Testnet.usdc().wire;
    let amount = |typed: &str| Amount::parse(typed).unwrap();
    let hype = |typed: &str| typed.parse().unwrap();
    let mut nonces = from..;
    let mut nonce = || nonces.next().unwrap();
    let mut every: Vec<Box<dyn UserAction>> = vec![
        Box::new(UsdSend::new(other, amount("7"), nonce())),
        Box::new(SpotSend::new(other, usdc, amount("0.5"), nonce())),
        Box::new(SendAsset::new(other, PERP_DEX, SPOT_DEX, usdc, amount("1.25"), nonce())),
        Box::new(UsdClassTransfer::new(amount("12.50"), true, nonce())),
        Box::new(UsdClassTransfer::new(amount("12.50"), false, nonce()).for_sub_account(other)),
        Box::new(Withdraw3::new(me, amount("25"), nonce())),
        Box::new(CDeposit::new(hype("100"), nonce()).unwrap()),
        Box::new(CWithdraw::new(hype("1.5"), nonce()).unwrap()),
        Box::new(TokenDelegate::delegate(other, hype("100"), nonce()).unwrap()),
        Box::new(TokenDelegate::undelegate(other, hype("100"), nonce()).unwrap()),
        Box::new(LinkStakingUser::request(other, nonce())),
        Box::new(LinkStakingUser::finalize(other, nonce())),
        Box::new(StakingLinkDisableTradingUser::new(other, nonce())),
        Box::new(ApproveAgent::new(other, "desk two", nonce())),
        Box::new(ApproveAgent::unnamed(other, nonce())),
        Box::new(ApproveBuilderFee::new(other, BuilderFee::from_tenths(10), nonce())),
        Box::new(UserPortfolioMargin::new(me, true, nonce())),
        Box::new(ConvertToMultiSigUser::new(&[me, other], 2, nonce()).unwrap()),
        Box::new(ConvertToMultiSigUser::single(nonce())),
    ];
    for mode in AbstractionMode::ALL {
        every.push(Box::new(UserSetAbstraction::new(me, mode, nonce())));
    }
    // Empty, shorter than one 32-byte word, and longer.
    for data in [Vec::new(), vec![0x12, 0x34, 0xab, 0xcd], vec![7; 100]] {
        let to = Destination::evm(other, 998);
        every.push(Box::new(SendToEvmWithData::new(usdc, amount("10.5"), PERP_DEX, to, 200_000, data, nonce())));
    }
    every
}
