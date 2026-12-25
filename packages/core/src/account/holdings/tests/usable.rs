//! What each mode lets an order draw on, from one account made by hand: USDC and USDT0 in spot, 10
//! HYPE, and something on the main dex and on `xyz`. The live unified and standard accounts run in
//! the mocked journeys.

use crate::client::USDC_INDEX as USDC;

use super::*;
use crate::account::fixtures::{dec, read};
use crate::account::holdings::perps::{ClearinghouseState, MarginSummary};
use crate::account::holdings::spot::{SpotBalance, SpotState};
use crate::account::holdings::standing::DexState;
use crate::account::settings::mode::Abstraction;

/// USDT0's token index, which backs the `cash` dex.
const USDT: u32 = 268;

/// Each dex's `collateralToken`, as mainnet `allPerpMetas` lists them: USDC for the main dex, `xyz`
/// and `abcd`, USDH (360) for `flx`, USDE (235) for `hyna`, USDT0 for `cash`.
fn collateral() -> Collateral {
    [("", 0), ("xyz", 0), ("abcd", 0), ("flx", 360), ("hyna", 235), ("cash", USDT)]
        .into_iter()
        .map(|(dex, token)| (dex.to_owned(), token))
        .collect()
}

fn dex(name: &str, withdrawable: &str) -> DexState {
    DexState {
        dex: name.to_owned(),
        state: ClearinghouseState {
            margin_summary: MarginSummary { account_value: dec(withdrawable), ..MarginSummary::default() },
            withdrawable: dec(withdrawable),
            ..ClearinghouseState::default()
        },
    }
}

fn row(coin: &str, token: u32, total: &str, hold: &str) -> SpotBalance {
    SpotBalance {
        coin: coin.to_owned(),
        token: Some(token),
        total: dec(total),
        hold: dec(hold),
        ..SpotBalance::default()
    }
}

/// 500 USDC with 120 held, 80 USDT0, 10 HYPE; 100 on the main dex, 25 on `xyz` and 7 USDT0 on `cash`.
fn standing(mode: Option<Abstraction>) -> Standing {
    Standing {
        mode,
        dexes: vec![dex("", "100"), dex("xyz", "25"), dex("cash", "7")],
        spot: Some(SpotState {
            balances: vec![row("USDC", USDC, "500", "120"), row("USDT0", USDT, "80", "0"), row("HYPE", 150, "10", "0")],
            ..SpotState::default()
        }),
        heard: None,
    }
}

fn hype_at_40(coin: &str) -> Option<Dec> {
    match coin {
        "HYPE" => Some(dec("40")),
        "UBTC" => Some(dec("80000")),
        _ => None,
    }
}

#[test]
fn each_mode_draws_each_market_on_the_balance_it_keeps_for_it() {
    use Abstraction::{DexAbstraction, Disabled, UnifiedAccount};
    let perps = |dex: &'static str| Surface::Perps { dex };
    let own = |dex: &str| Source::Perps { dex: dex.to_owned() };
    let spot = Surface::Spot { quote: USDC };
    for (mode, surface, amount, token, from) in [
        (Some(Disabled), perps(""), "100", USDC, own("")),
        (Some(Disabled), perps("xyz"), "25", USDC, own("xyz")),
        (Some(Disabled), spot, "380", USDC, Source::Spot),
        (Some(Disabled), Surface::Outcomes, "380", USDC, Source::Spot),
        (Some(Disabled), Surface::Spot { quote: USDT }, "80", USDT, Source::Spot),
        (Some(Disabled), perps("cash"), "7", USDT, own("cash")),
        (Some(Disabled), perps("hyna"), "0", 235, own("hyna")),
        (None, perps("xyz"), "25", USDC, own("xyz")),
        (Some(UnifiedAccount), perps("xyz"), "380", USDC, Source::Unified),
        (Some(UnifiedAccount), perps("cash"), "80", USDT, Source::Unified),
        (Some(UnifiedAccount), spot, "380", USDC, Source::Unified),
        (Some(UnifiedAccount), Surface::Outcomes, "380", USDC, Source::Unified),
        (Some(DexAbstraction), perps("xyz"), "100", USDC, Source::NativePerps),
        (Some(DexAbstraction), perps(""), "100", USDC, own("")),
        (Some(DexAbstraction), perps("cash"), "80", USDT, Source::Spot),
        (Some(DexAbstraction), spot, "380", USDC, Source::Spot),
    ] {
        let standing = standing(mode.clone());
        let usable = standing.usable(surface, &collateral(), hype_at_40);
        let expected = Usable { amount: dec(amount), token, from, borrowable: Dec::ZERO };
        assert_eq!(usable, expected, "{mode:?} on {surface:?}");
        let listed = standing.balances(&collateral());
        let paying = payer(&listed, surface, &collateral()).map_or(Dec::ZERO, |balance| balance.available);
        assert_eq!(paying, usable.amount, "{mode:?} on {surface:?}: the balance listed as paying for it");
    }
    let mut unread = standing(None);
    assert!(!unread.pools(), "a mode not read is standard");
    if let Some(spot) = unread.spot.as_mut() {
        spot.portfolio_margin_enabled = Some(true);
    }
    assert_eq!((unread.keeping(), unread.pools()), (Keeping::Portfolio, true), "unless spot says portfolio margin");
}

/// A change to the spot answer, made before a case is read.
type Change = fn(&mut SpotState);

/// 10 HYPE at 40 is 400, lent against at 0.65 unless the row says its own; 0.01 BTC at 80000 at
/// 0.5. Less what is owed, held to what USDC has free after maintenance, on no more than a million HYPE,
/// and nothing once liquidatable. No row here says the venue's own figure, without which USDT0 borrows
/// nothing.
#[test]
fn portfolio_margin_adds_what_it_would_lend_against_its_collateral() {
    let usdc = Surface::Spot { quote: USDC };
    let cases: [(Change, Surface<'_>, &str, &str); 7] = [
        (|_| {}, Surface::Perps { dex: "" }, "640", "260"),
        (|spot| spot.balances[0].borrowed = Some(dec("60")), usdc, "580", "200"),
        (|_| {}, Surface::Perps { dex: "cash" }, "80", "0"),
        (|spot| spot.balances.push(row("UBTC", 197, "0.01", "0")), usdc, "1040", "660"),
        (
            |spot| {
                spot.balances[2].ltv = Some(dec("0.5"));
                spot.token_to_available_after_maintenance = vec![(USDC, dec("150")), (150, dec("10"))];
            },
            usdc,
            "530",
            "150",
        ),
        (|spot| spot.balances[2].total = dec("1500000"), usdc, "26000380", "26000000"),
        (|spot| spot.portfolio_margin_ratio = Some(dec("0.96")), usdc, "380", "0"),
    ];
    for (change, surface, amount, borrowable) in cases {
        let mut standing = standing(Some(Abstraction::PortfolioMargin));
        change(standing.spot.as_mut().unwrap());
        let usable = standing.usable(surface, &collateral(), hype_at_40);
        assert_eq!(
            (usable.amount, usable.borrowable, usable.from),
            (dec(amount), dec(borrowable), Source::PortfolioMargin),
            "{surface:?}: {amount}"
        );
    }
}

/// Portfolio margin, live: all an order may use is `total - hold`, the venue's own figure, and the
/// formula agrees with it. 2026-10-06: 0.55817531 + 268.81821068 of USDC, against what HYPE lends at
/// 0.65 less the 89.3303277 owed; HYPE/USDC traded between 91.375 and 92.791 in the two hours around
/// the read (`candleSnapshot` of `@107`).
#[test]
fn portfolio_margin_s_room_is_the_venue_s_own_negative_hold() {
    let spot: SpotState = read(
        r#"{"balances":[{"coin":"USDC","token":0,"total":"0.55817531","hold":"-268.81821068","entryNtl":"0.0","spotHold":"0.55817531","ltv":"0.0","borrowed":"89.3303277"},{"coin":"HYPE","token":150,"total":"6.02901107","hold":"1.50143146","entryNtl":"0.0","ltv":"0.65","supplied":"6.02901107"}]}"#,
    );
    let mut standing = Standing { mode: Some(Abstraction::PortfolioMargin), spot: Some(spot), ..Standing::default() };
    let at = |standing: &Standing, price: &'static str| {
        standing.usable(Surface::Outcomes, &collateral(), move |coin: &str| (coin == "HYPE").then(|| dec(price)))
    };
    let venue = at(&standing, "1");
    assert_eq!((venue.amount, venue.borrowable), (dec("269.37638599"), dec("269.37638599")), "nothing free, all lent");
    let usdc = &mut standing.spot.as_mut().unwrap().balances[0];
    (usdc.hold, usdc.spot_hold) = (usdc.total, None);
    let (low, high) = (at(&standing, "91.375").amount, at(&standing, "92.791").amount);
    assert_eq!((low, high), (dec("268.7552485388125"), dec("274.3043503276405")));
    assert!(low <= venue.amount && venue.amount <= high, "{venue:?} within {low} and {high}");
}

/// Three more, live 2026-12-24: one that owes both stablecoins (its totals are negative), one with USDC
/// held by spot orders, and one with room past the docs' cap of 1M USDT0 a user. USDT0 is lent as USDC
/// is, on the `cash` dex and on spot pairs, though neither account holds any.
#[test]
fn portfolio_margin_lends_usdt0_too_as_the_venue_says() {
    for (rows, usdc, usdt) in [
        (
            r#"{"coin":"USDC","token":0,"total":"-17807.20866141","hold":"-17845.3715384","entryNtl":"0.0","spotHold":"-17807.20866141","ltv":"0.0","borrowed":"18873.97496941"},{"coin":"USDT0","token":268,"total":"-8.14100877","hold":"-46.31762934","entryNtl":"-8.14100877","spotHold":"-8.14100877","ltv":"0.0","borrowed":"8.14100878"}"#,
            ("38.16287699", "38.16287699"),
            "38.17662057",
        ),
        (
            r#"{"coin":"USDC","token":0,"total":"3484.10589748","hold":"1293.85789771","entryNtl":"0.0","spotHold":"1310.8168317","ltv":"0.0","supplied":"2169.88089849"},{"coin":"USDT0","token":268,"total":"0.0","hold":"-16.96504139","entryNtl":"0.0","spotHold":"0.0","ltv":"0.0"}"#,
            ("2190.24799977", "16.95893399"),
            "16.96504139",
        ),
        (
            r#"{"coin":"USDC","token":0,"total":"184919.2815472099","hold":"-5500881.5469797794","entryNtl":"0.0","spotHold":"184919.2815472099","ltv":"0.0","borrowed":"815317.17066731"},{"coin":"USDT0","token":268,"total":"0.0","hold":"-999999.99999999","entryNtl":"0.0","spotHold":"0.0","ltv":"0.0"}"#,
            ("5685800.8285269893", "5685800.8285269893"),
            "999999.99999999",
        ),
    ] {
        let spot: SpotState = read(&format!(r#"{{"portfolioMarginEnabled":true,"balances":[{rows}]}}"#));
        let mut standing = Standing { spot: Some(spot), ..Standing::default() };
        let on = |standing: &Standing, surface: Surface<'_>| {
            let usable = standing.usable(surface, &collateral(), |_| None);
            (usable.amount, usable.borrowable)
        };
        assert_eq!(on(&standing, Surface::Perps { dex: "" }), (dec(usdc.0), dec(usdc.1)));
        for surface in [Surface::Perps { dex: "cash" }, Surface::Spot { quote: USDT }] {
            assert_eq!(on(&standing, surface), (dec(usdt), dec(usdt)), "{surface:?}");
        }
        standing.spot.as_mut().unwrap().portfolio_margin_ratio = Some(dec("0.96"));
        assert_eq!(on(&standing, Surface::Spot { quote: USDT }).1, Dec::ZERO, "nothing once liquidatable");
    }
}

/// A spot pair's quote is paid from spot though no dex posts it, on every mode.
#[test]
fn a_quote_no_dex_posts_is_still_paid_from_spot() {
    use Abstraction::{Default, DexAbstraction, PortfolioMargin, UnifiedAccount};
    for mode in [Default, DexAbstraction, UnifiedAccount, PortfolioMargin] {
        let usable = standing(Some(mode.clone())).usable(Surface::Spot { quote: USDT }, &Collateral::new(), |_| None);
        assert_eq!((usable.amount, usable.token), (dec("80"), USDT), "{mode:?}");
    }
}
