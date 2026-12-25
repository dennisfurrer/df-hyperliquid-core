//! USDC back to Core against calldata eth_abi made, on the contracts both networks answered for.

use super::*;
use crate::utils::hex;

#[test]
fn usdc_goes_to_core_as_an_approval_and_a_deposit() {
    let [approve, deposit] = usdc_to_core(Network::Mainnet, "100".parse().unwrap(), CoreBalance::Perps).unwrap();
    assert_eq!((approve.to, approve.value), (Some(evm_usdc(Network::Mainnet)), U256::ZERO));
    assert_eq!(
        hex::encode_prefixed(&approve.data),
        "0x095ea7b30000000000000000000000006b9e773128f453f5c2c60935ee2de2cbc5390a240000000000000000000000000000000000000000000000000000000005f5e100"
    );
    assert_eq!((deposit.to, deposit.value), (Some(deposit_wallet(Network::Mainnet)), U256::ZERO));
    assert_eq!(
        hex::encode_prefixed(&deposit.data),
        "0x2b2dfd2c0000000000000000000000000000000000000000000000000000000005f5e1000000000000000000000000000000000000000000000000000000000000000000"
    );
    let [_, spot] = usdc_to_core(Network::Mainnet, "0.000001".parse().unwrap(), CoreBalance::Spot).unwrap();
    assert_eq!(
        hex::encode_prefixed(&spot.data),
        "0x2b2dfd2c000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000000000ffffffff"
    );
    for refused in ["0", "-1", "0.0000001"] {
        assert!(usdc_to_core(Network::Testnet, refused.parse().unwrap(), CoreBalance::Spot).is_err(), "{refused}");
    }
}
