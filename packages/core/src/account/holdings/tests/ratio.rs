//! The unified account ratio against the docs' own function (`computeUnifiedAccountRatio`), run in node
//! over the same figures.

use super::*;
use crate::account::fixtures::{PERP_UNIFIED, PERP_UNIFIED_XYZ, SPOT_UNIFIED, dec, read};
use crate::account::holdings::perps::{AssetPosition, ClearinghouseState};
use crate::account::holdings::spot::{SpotBalance, SpotState};
use crate::account::holdings::standing::DexState;
use crate::account::settings::mode::Abstraction;

/// USDT0's token index, which backs the `cash` dex.
const USDT: u32 = 268;

/// A dex whose cross positions need `cross`, with one isolated position a figure of `isolated`.
fn dex(name: &str, cross: &str, isolated: &[&str]) -> DexState {
    let position = |margin: &&str| -> AssetPosition {
        read(&format!(
            r#"{{"type":"oneWay","position":{{"coin":"xyz:TSLA","szi":"1.0","leverage":{{"type":"isolated","value":5,"rawUsd":"-300.0"}},"entryPx":"400.0","positionValue":"400.0","unrealizedPnl":"0.0","marginUsed":"{margin}","maxLeverage":10}}}}"#
        ))
    };
    let state = ClearinghouseState {
        cross_maintenance_margin_used: dec(cross),
        asset_positions: isolated.iter().map(position).collect(),
        ..ClearinghouseState::default()
    };
    DexState { dex: name.to_owned(), state }
}

fn holds(token: u32, total: &str) -> SpotBalance {
    SpotBalance { token: Some(token), total: dec(total), ..SpotBalance::default() }
}

/// 1000 USDC and 90 USDT0 in spot.
fn unified(dexes: Vec<DexState>) -> Standing {
    Standing {
        mode: Some(Abstraction::UnifiedAccount),
        dexes,
        spot: Some(SpotState { balances: vec![holds(0, "1000"), holds(USDT, "90")], ..SpotState::default() }),
        heard: None,
    }
}

/// The recorded unified account, 2026-10-08; then two dexes on USDC, 150 needed over the 900 left beside
/// an isolated position's 100, and one on USDT0 that needs 60 of 90, which is the higher.
#[test]
fn a_unified_account_s_ratio_is_the_highest_of_its_collateral_tokens() {
    let collateral = Collateral::new().with("cash", USDT);
    let recorded = Standing {
        mode: Some(Abstraction::UnifiedAccount),
        dexes: vec![
            DexState { dex: String::new(), state: read(PERP_UNIFIED) },
            DexState { dex: "xyz".to_owned(), state: read(PERP_UNIFIED_XYZ) },
        ],
        spot: Some(read(SPOT_UNIFIED)),
        heard: None,
    };
    assert_eq!(recorded.unified_ratio(&collateral), Some(dec("0.0345971727")));
    for (cash, ratio) in [("0", "0.1666666667"), ("60", "0.6666666667")] {
        let account = unified(vec![dex("", "120", &[]), dex("xyz", "30", &["100"]), dex("cash", cash, &[])]);
        assert_eq!(account.unified_ratio(&collateral), Some(dec(ratio)), "{cash} needed on cash");
    }
    assert_eq!(unified(vec![dex("", "0", &["999"])]).unified_ratio(&collateral), Some(Dec::ZERO), "no cross position");
}

/// With all of a token in isolated positions, or none held, its cross positions have nothing behind
/// them: the docs' function leaves the token out and answers 0. Another mode has no such ratio.
#[test]
fn nothing_left_to_back_cross_positions_reads_as_one_and_another_mode_as_none() {
    let collateral = Collateral::new().with("cash", USDT).with("flx", 360);
    for bare in [dex("", "5", &["1000"]), dex("", "5", &["1200"]), dex("flx", "5", &[])] {
        assert_eq!(unified(vec![bare]).unified_ratio(&collateral), Some(Dec::ONE));
    }
    for mode in [Some(Abstraction::Default), Some(Abstraction::PortfolioMargin), None] {
        let other = Standing { mode: mode.clone(), ..unified(vec![dex("", "120", &[])]) };
        assert_eq!(other.unified_ratio(&collateral), None, "{mode:?}");
    }
    assert_eq!(Standing { spot: None, ..unified(Vec::new()) }.unified_ratio(&collateral), None, "spot not read");
}
