//! A builder's fee split with up to five accounts, in thousandths of a percent of it, as the
//! exchange endpoint docs describe the builder's `s`.

use super::*;
use crate::trade::builder::{Builder, BuilderFee, BuilderSetting};
use crate::utils::AssetKind;

fn address(byte: u8) -> Address {
    Address::from_bytes([byte; 20])
}

fn sub(byte: u8, share: u32) -> SubBuilder {
    SubBuilder::new(address(byte), share)
}

#[test]
fn a_builder_s_fee_is_split_in_the_order_given_and_named_after_it() {
    let builder = Builder::new(address(1), BuilderFee::from_tenths(10));
    let alone = r#"{"b":"0x0101010101010101010101010101010101010101","f":10"#;
    assert_eq!(builder.wire().to_json().compact(), format!("{alone}}}"), "no key for no shares");
    assert_eq!(builder.sharing(&[]), Ok(builder));
    let split = builder.sharing(&[sub(2, 50_000), sub(3, 1)]).unwrap();
    assert_eq!(
        split.wire().to_json().compact(),
        format!(
            r#"{alone},"s":[{{"b":"{}","s":50000}},{{"b":"{}","s":1}}]}}"#,
            address(2).to_hex(),
            address(3).to_hex()
        )
    );
    let shares: Vec<(Address, u32)> = split.shares().map(|sub| (sub.address(), sub.share())).collect();
    assert_eq!(shares, [(address(2), 50_000), (address(3), 1)]);

    let setting = BuilderSetting::flat(address(1), BuilderFee::from_tenths(10));
    let shared = setting.sharing(&[sub(2, 50_000), sub(3, 1)]).unwrap();
    for kind in AssetKind::ALL {
        assert_eq!(shared.on(kind), Ok(split), "every order routed through the setting shares alike");
    }
}

#[test]
fn shares_are_five_at_most_positive_and_no_more_than_the_whole_fee() {
    let builder = Builder::new(address(1), BuilderFee::from_tenths(10));
    let fifths = |count: u8| (0..count).map(|byte| sub(byte, WHOLE_FEE / 5)).collect::<Vec<_>>();
    assert_eq!(builder.sharing(&fifths(5)).map(|split| split.shares().count()), Ok(5), "all of it, to five");
    for (shares, refused) in [
        (fifths(6), BadShares::Count(6)),
        (vec![sub(2, 1), sub(3, 0)], BadShares::Nothing(address(3))),
        (vec![sub(2, WHOLE_FEE), sub(3, 1)], BadShares::TooMuch(100_001)),
        (vec![sub(2, u32::MAX), sub(3, u32::MAX)], BadShares::TooMuch(8_589_934_590)),
    ] {
        assert_eq!(builder.sharing(&shares), Err(refused));
    }
}
