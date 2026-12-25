//! Where a staking link stands, as `userFees` writes it. The two actions sign as the SDKs do in
//! `tests/conformance/additions.rs`.

use super::*;

const A: &str = "0x0d1d9635d0640821d15e323ac8adadfa9c111414";

fn address() -> Address {
    A.parse().unwrap()
}

/// Asked for, then the two ends of a link that stands, each naming the other; and a state not seen yet,
/// which must not keep an account's fees from reading.
#[test]
fn a_link_reads_from_either_end_and_a_state_not_known_as_unknown() {
    for (said, link) in [
        (format!(r#"{{"type":"requested","stakingUser":"{A}"}}"#), StakingLink::Requested { staking_user: address() }),
        (
            format!(r#"{{"type":"tradingUser","stakingUser":"{A}"}}"#),
            StakingLink::TradingUser { staking_user: address() },
        ),
        (
            format!(r#"{{"type":"stakingUser","tradingUser":"{A}"}}"#),
            StakingLink::StakingUser { trading_user: address() },
        ),
        (format!(r#"{{"type":"disabled","since":1,"by":"{A}"}}"#), StakingLink::Unknown),
    ] {
        assert_eq!(serde_json::from_str::<StakingLink>(&said).unwrap(), link, "{said}");
    }
    assert_eq!((LinkStakingUser::KEY, StakingLinkDisableTradingUser::KEY), (Signers::Main, Signers::Main));
}
