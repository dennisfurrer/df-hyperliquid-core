//! The reserve math against every reserve on file:
//!
//! - `reserves.json`: live `allBorrowLendReserveStates`, mainnet and testnet,
//!   2026-10-08; `reserve.json`: live `borrowLendReserveState`, the same day;
//! - the portfolio-margin fixture: an account's spot and lending as it
//!   answered on mainnet 2026-10-02, and the reserves of 2026-09-30.
//!
//! What each test expects was worked out from the recorded figures by hand.

use std::collections::BTreeMap;

use crate::client::Network;
use crate::utils::Dec;
use serde::Deserialize;

use super::*;
use crate::earn::lending::state::{ReserveState, UserState};

const RESERVES: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/lend/reserves.json"));
const RESERVE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/lend/reserve.json"));
const PORTFOLIO: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/lend/portfolio_margin.json"));

fn dec(text: &str) -> Dec {
    Dec::parse(text).unwrap()
}

fn reserves(network: Network) -> Vec<(u32, ReserveState)> {
    let all: BTreeMap<String, Vec<(u32, ReserveState)>> = serde_json::from_str(RESERVES).unwrap();
    all[network.name()].clone()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Portfolio {
    spot_clearinghouse_state: Spot,
    borrow_lend_user_state: UserState,
    all_borrow_lend_reserve_states: Vec<(u32, ReserveState)>,
}

#[derive(Deserialize)]
struct Spot {
    balances: Vec<Balance>,
}

#[derive(Deserialize)]
struct Balance {
    token: u32,
    total: Dec,
}

fn portfolio() -> Portfolio {
    serde_json::from_str(PORTFOLIO).unwrap()
}

/// Every recorded reserve, from three days and both networks.
fn every_reserve() -> Vec<(String, u32, ReserveState)> {
    let mut all = Vec::new();
    for network in Network::ALL {
        all.extend(reserves(network).into_iter().map(|(token, state)| (network.name().to_owned(), token, state)));
    }
    let single: BTreeMap<String, ReserveState> = serde_json::from_str(RESERVE).unwrap();
    all.extend(single.into_iter().map(|(network, state)| (format!("{network} single"), 0, state)));
    all.extend(
        portfolio()
            .all_borrow_lend_reserve_states
            .into_iter()
            .map(|(token, state)| ("portfolio margin".to_owned(), token, state)),
    );
    all
}

/// Utilization is borrowed over supplied, and the supply rate the borrow
/// rate times utilization less the tenth the protocol keeps, both to ten
/// places: so on every reserve read.
#[test]
fn utilization_and_the_supply_rate_follow_from_the_reserve() {
    let all = every_reserve();
    assert_eq!(all.len(), 7 + 5 + 2 + 5);
    for (from, token, reserve) in all {
        assert_eq!(reserve.utilization_now(), Some(reserve.utilization), "{from} {token}: utilization");
        assert_eq!(reserve.supply_rate_now(), reserve.supply_yearly_rate, "{from} {token}: the supply rate");
        assert_eq!(borrow_rate(reserve.utilization), reserve.borrow_yearly_rate, "{from} {token}: the borrow rate");
    }
}

/// The venue's docs: 5% a year, and 4.75 more per unit of utilization past
/// 80%. No reserve on file has passed 80%, so the kink is the docs' alone.
#[test]
fn the_borrow_rate_turns_up_past_eighty_percent() {
    assert_eq!(borrow_rate(Dec::ZERO), dec("0.05"));
    assert_eq!(borrow_rate(dec("0.8")), dec("0.05"));
    assert_eq!(borrow_rate(dec("0.9")), dec("0.525"));
    assert_eq!(borrow_rate(Dec::ONE), dec("1"));
    assert_eq!(supply_rate(dec("0.05"), dec("0.7424337969")), dec("0.0334095209"));
}

#[test]
fn a_reserve_values_collateral_and_says_what_it_can_still_lend() {
    let mainnet = reserves(Network::Mainnet);
    let hype = &reserve(&mainnet, 150).unwrap();
    assert_eq!(hype.value_of(dec("10")), Some(dec("835.09")));
    assert_eq!(hype.backing(dec("10")), Some(dec("542.8085")), "at its 0.65 loan to value");
    let usdc = reserve(&mainnet, 0).unwrap();
    assert_eq!(usdc.lendable(), dec("137147223.4528518021"));
    assert_ne!(
        usdc.total_supplied.checked_sub(usdc.total_borrowed),
        Some(usdc.lendable()),
        "live, the balance is near, but not exactly, supplied less borrowed"
    );
    assert_eq!(usdc.backing(dec("100")), Some(Dec::ZERO), "USDC backs no borrow");
    let testnet = reserves(Network::Testnet);
    assert_eq!(reserve(&testnet, 1105).map(|hype| hype.ltv), Some(dec("0.65")), "HYPE is 1105 on testnet");
    assert!(reserve(&testnet, 150).is_none(), "and 150 is no reserve there");
}

/// An account's lending state: `supplied` of `token`, and `usdc` owed.
fn lending(token: u32, supplied: &str, usdc: &str, health: &str) -> UserState {
    serde_json::from_str(&format!(
        r#"{{"tokenToState":[[0,{{"borrow":{{"basis":"{usdc}","value":"{usdc}"}},"supply":{{"basis":"0.0","value":"0.0"}}}}],[{token},{{"borrow":{{"basis":"0.0","value":"0.0"}},"supply":{{"basis":"{supplied}","value":"{supplied}"}}}}]],"health":"{health}","healthFactor":null}}"#
    ))
    .unwrap()
}

/// What is supplied at its oracle price and loan to value, less what is owed, at most what USDC's
/// reserve holds and the caps leave.
#[test]
fn what_can_still_be_borrowed() {
    let mainnet = reserves(Network::Mainnet);
    let left = |supplied: &str, owed: &str| still_borrowable(&mainnet, &lending(150, supplied, owed, "healthy"));
    assert_eq!(left("10", "0"), dec("542.8085"));
    assert_eq!(left("10", "25"), dec("517.8085"));
    assert_eq!(left("10", "600"), Dec::ZERO, "owing more than it backs");
    assert_eq!(left("1000000000", "0"), USER_BORROW_CAP, "the user cap");
    assert_eq!(left("1000000000", "49000000"), dec("1000000"), "of which what it owes already is used");
    let usdc = still_borrowable(&mainnet, &lending(0, "1000", "0", "healthy"));
    assert_eq!(usdc, Dec::ZERO, "USDC backs nothing");
    let testnet = reserves(Network::Testnet);
    assert_eq!(still_borrowable(&testnet, &lending(1105, "2", "0", "healthy")), dec("90.51315"));
    assert_eq!(
        still_borrowable(&testnet, &lending(150, "2", "0", "healthy")),
        Dec::ZERO,
        "testnet's 150 is no reserve"
    );
    for word in ["marketLiquidatable", "backstopLiquidatable"] {
        assert_eq!(still_borrowable(&mainnet, &lending(150, "10", "25", word)), Dec::ZERO, "{word}");
    }

    // The docs' example: 100 HYPE at $40 and 0.65 back 2600 USDC, of which 2000 is borrowed.
    let at = |mut reserves: Vec<(u32, ReserveState)>, px: &str| {
        reserves.iter_mut().filter(|(token, _)| *token == 150).for_each(|(_, hype)| hype.oracle_px = dec(px));
        reserves
    };
    let forty = at(mainnet.clone(), "40");
    let example = lending(150, "100", "2000", "healthy");
    assert_eq!(still_borrowable(&forty, &example), dec("600"));
    #[allow(deprecated)]
    let as_before = borrowable(&[(150, dec("5"))], &forty, &example);
    assert_eq!(as_before, dec("600"), "what is only held in spot backs nothing");

    // The portfolio-margin account was read two days after the reserves, when HYPE was near 86.6 by its
    // health factor: 0.9946 of what it owes, so nothing more.
    let Portfolio { borrow_lend_user_state: state, all_borrow_lend_reserve_states: reserves, .. } = portfolio();
    assert_eq!(still_borrowable(&reserves, &state), dec("5.7847209891075"), "at 89.785");
    assert_eq!(still_borrowable(&at(reserves, "86.63"), &state), Dec::ZERO);
}

/// The portfolio-margin account's holdings are listed as supplied, so they are its collateral.
#[test]
fn a_portfolio_margin_account_s_balance_is_its_supply() {
    let portfolio = portfolio();
    for line in portfolio.spot_clearinghouse_state.balances.iter().filter(|line| line.token == 150) {
        assert_eq!(line.total, portfolio.borrow_lend_user_state.supplied(150));
    }
}

/// `healthy` is safe, each liquidatable word is liquidatable, and anything else (the live `atRisk`)
/// is near.
#[test]
fn health_reads_as_a_risk() {
    let state = portfolio().borrow_lend_user_state;
    assert_eq!(state.health, "atRisk");
    assert_eq!(state.risk(), Risk::Near);
    assert_eq!(state.factor(), Some(dec("0.994555261")));
    assert_eq!(state.borrowed(0), dec("188.39764406"));
    assert_eq!(state.supplied(150), dec("3.32730523"));
    assert_eq!(state.position(150).map(|position| position.borrow.basis), Some(Dec::ZERO), "no basis written");
    assert_eq!(state.positions().count(), 2);
    let owed = state.position(0).unwrap().borrow;
    assert_eq!(owed.interest(), Some(dec("0.00064406")), "owed now less what was borrowed");
    for (word, risk) in [
        ("healthy", Risk::Safe),
        ("marketLiquidatable", Risk::Liquidatable),
        ("backstopLiquidatable", Risk::Liquidatable),
        ("liquidatable", Risk::Liquidatable),
        ("somethingNew", Risk::Near),
    ] {
        let state: UserState =
            serde_json::from_str(&format!(r#"{{"tokenToState":[],"health":"{word}","healthFactor":null}}"#)).unwrap();
        assert_eq!(state.risk(), risk, "{word}");
    }
}
