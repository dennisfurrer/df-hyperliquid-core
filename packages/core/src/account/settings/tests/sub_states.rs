//! `subAccounts2` against a mainnet answer, 2026-12-24: a subaccount with positions on two of its five
//! dexes.

use super::*;
use crate::account::fixtures::{dec, read};
use crate::account::settings::mode::Abstraction;

const SUBS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/account/sub_states_mainnet.json"));

/// Each dex by its name, the perps added up over them, spot and the mode beside them. One that has traded
/// nothing and was never set to a mode lists no dex and says no mode.
#[test]
fn a_subaccount_reads_with_its_state_on_every_dex_and_its_mode() {
    let subs: Vec<SubAccountStates> = read(SUBS);
    let sub = &subs[0];
    let dexes: Vec<&str> = sub.dex_to_clearinghouse_state.iter().map(|(dex, _)| dex.as_str()).collect();
    assert_eq!(dexes, ["", "io", "mkts", "para", "xyz"]);
    let coins = |dex: &str| sub.on(dex).unwrap().positions().map(|position| position.coin.clone()).collect::<Vec<_>>();
    assert_eq!((coins(""), coins("para"), coins("xyz")), (vec!["HYPE".into()], vec!["para:HYPE2".into()], vec![]));
    assert!(sub.on("cash").is_none());
    assert_eq!(sub.equity(), Some(dec("3528.065568")), "2215.696871, 220.977802, 59, 253.196654 and 779.194241");
    assert_eq!(sub.spot_state.as_ref().and_then(|spot| spot.usdc()).map(|usdc| usdc.total), Some(dec("353.1098059")));
    assert_eq!(sub.mode(), Abstraction::Disabled);
    assert_eq!(sub.account(), AccountRef::sub(sub.master, sub.sub_account_user));

    let idle: SubAccountStates = read(&format!(
        r#"{{"name":"idle","subAccountUser":"{}","master":"{}","dexToClearinghouseState":[]}}"#,
        sub.sub_account_user, sub.master
    ));
    assert_eq!((idle.equity(), idle.mode(), idle.spot_state), (Some(Dec::ZERO), Abstraction::Default, None));
}
