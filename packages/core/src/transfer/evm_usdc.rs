//! USDC between HyperEVM and HyperCore, which goes through Circle's deposit wallet. The contract
//! `spotMeta` lists for USDC is that wallet, not the ERC-20: no one but the venue may call its
//! `transfer`, and USDC sent to USDC's system address is not credited. Into Core, the account approves
//! the wallet on the ERC-20 and calls its `deposit` ([`usdc_to_core`]). Out of Core it is a send to the
//! system address like any token's ([`Ctx::to_evm`](crate::transfer::Ctx::to_evm)), and the wallet pays
//! the ERC-20 out.
//!
//! From the wallet's published source (circlefin/hyperevm-circle-contracts, `CoreDepositWallet.sol`)
//! and what the contracts answered on both networks on 2026-12-24.

use crate::client::Network;
use crate::client::evm::tx::Call;
use crate::client::evm::u256::{BadAmount, U256};
use crate::transfer::erc20;
use crate::utils::{Address, Dec, USDC_DECIMALS};

const fn address(text: &str) -> Address {
    match Address::parse_const(text) {
        Some(address) => address,
        None => Address::ZERO,
    }
}

/// `deposit(uint256,uint32)`: an amount in millionths, then where on Core it goes.
pub const DEPOSIT: [u8; 4] = [0x2b, 0x2d, 0xfd, 0x2c];

/// The USDC ERC-20 on HyperEVM, whose balance an account sees there.
#[must_use]
pub const fn evm_usdc(network: Network) -> Address {
    match network {
        Network::Mainnet => address("0xb88339cb7199b77e23db6e890353e22632ba630f"),
        Network::Testnet => address("0x2b3370ee501b4a559b57d449569354196457d8ab"),
    }
}

/// Circle's `CoreDepositWallet`, which `spotMeta` lists as USDC's contract.
#[must_use]
pub const fn deposit_wallet(network: Network) -> Address {
    match network {
        Network::Mainnet => address("0x6b9e773128f453f5c2c60935ee2de2cbc5390a24"),
        Network::Testnet => address("0x0b80659a4076e9e93c7dbe0f10675a16a3e5c206"),
    }
}

/// The balance on Core a deposit from HyperEVM is credited to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CoreBalance {
    /// The main dex's perps. The wallet takes 1 USDC from a deposit for an address Core does not know
    /// yet. While its owner has forwarding switched off, it credits spot instead.
    Perps,
    /// Spot.
    Spot,
}

impl CoreBalance {
    /// The dex number `deposit` takes: 0 for the main dex, the largest `uint32` for spot.
    #[must_use]
    pub const fn dex(self) -> u32 {
        match self {
            CoreBalance::Perps => 0,
            CoreBalance::Spot => u32::MAX,
        }
    }
}

/// The two HyperEVM calls that bring `usdc` to `to` on Core, for the account that sends them: an
/// `approve` for exactly that much, then the `deposit`. Send the second once the first is mined; the
/// first is not needed while the wallet's allowance covers the amount
/// ([`erc20::allowance`] of [`evm_usdc`]). Exact, positive and at most six places.
pub fn usdc_to_core(network: Network, usdc: Dec, to: CoreBalance) -> Result<[Call; 2], BadAmount> {
    if !usdc.is_positive() {
        return Err(BadAmount::NotPositive(usdc));
    }
    let units = U256::from_dec(usdc, USDC_DECIMALS)?;
    let wallet = deposit_wallet(network);
    let mut deposit = DEPOSIT.to_vec();
    deposit.extend_from_slice(&units.to_be_bytes());
    deposit.extend_from_slice(&U256::from_u64(u64::from(to.dex())).to_be_bytes());
    let call = |to: Address, data: Vec<u8>| Call { to: Some(to), value: U256::ZERO, data };
    Ok([call(evm_usdc(network), erc20::approve(wallet, units)), call(wallet, deposit)])
}

#[cfg(test)]
#[path = "tests/evm_usdc.rs"]
mod tests;
