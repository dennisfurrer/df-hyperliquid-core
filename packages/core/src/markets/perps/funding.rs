//! Funding: settled rates (`fundingHistory`), an account's payments (`userFunding`) and the next
//! predicted rates (`predictedFundings`). Both histories answer at most [`FUNDING_PAGE`] rows, so a
//! long range is read in pages ([`funding_history_range`], [`next_page`]), or in windows a caller reads
//! at the same time ([`funding_windows`]).

use crate::client::{ApiError, Transport, info, info_request};
use crate::utils::dec::MAX_SCALE;
use crate::utils::{Address, Dec, Json, Round};
use serde::Deserialize;

/// A perp settles funding once an hour.
pub const FUNDING_INTERVAL_MS: u64 = 3_600_000;

/// How much settled history one read asks for: twenty days, 480 hourly settlements, under the
/// [`FUNDING_PAGE`] rows the venue answers at most.
pub const FUNDING_WINDOW_MS: u64 = 480 * FUNDING_INTERVAL_MS;

/// The most rows `fundingHistory` and `userFunding` answer at once.
pub const FUNDING_PAGE: usize = 500;

/// Hyperliquid's own name in `predictedFundings`.
pub const HL_PERP: &str = "HlPerp";

/// When the next settlement after `now_ms` is due: the next whole hour.
#[must_use]
pub const fn next_funding(now_ms: u64) -> u64 {
    (now_ms / FUNDING_INTERVAL_MS).saturating_add(1).saturating_mul(FUNDING_INTERVAL_MS)
}

/// `{"type":"fundingHistory","coin":..,"startTime":..}`, and `endTime` when given. A HIP-3 perp
/// is named by its full coin, `xyz:TSLA`.
#[must_use]
pub fn funding_history_request(coin: &str, start_ms: u64, end_ms: Option<u64>) -> String {
    let fields = window(("coin", Json::String(coin.to_owned())), start_ms, end_ms);
    info_request("fundingHistory", &fields)
}

/// `first`, then `startTime` and `endTime` when given, as a history read names its window.
fn window(first: (&'static str, Json), start_ms: u64, end_ms: Option<u64>) -> Vec<(&'static str, Json)> {
    let time = |ms: u64| Json::Number(ms.to_string());
    let mut fields = vec![first, ("startTime", time(start_ms))];
    fields.extend(end_ms.map(|end| ("endTime", time(end))));
    fields
}

/// One perp's settlements from `start_ms`, oldest first, at most [`FUNDING_PAGE`] of them.
pub async fn funding_history(
    transport: &impl Transport,
    coin: &str,
    start_ms: u64,
    end_ms: Option<u64>,
) -> Result<Vec<FundingRate>, ApiError> {
    info(transport, funding_history_request(coin, start_ms, end_ms)).await
}

/// One perp's settlements over a range of any length, oldest first: a read answers the oldest
/// [`FUNDING_PAGE`] from its start, and a full one is followed by a read from just past its last
/// settlement, as the docs say. Time before the perp was listed costs no read of its own.
pub async fn funding_history_range(
    transport: &impl Transport,
    coin: &str,
    start_ms: u64,
    end_ms: u64,
) -> Result<Vec<FundingRate>, ApiError> {
    let (mut read, mut from) = (Vec::new(), start_ms);
    while from <= end_ms {
        let page = funding_history(transport, coin, from, Some(end_ms)).await?;
        let last = page.iter().map(|rate| rate.time).max().filter(|_| page.len() >= FUNDING_PAGE);
        read.push(page);
        match last.and_then(|last| last.checked_add(1)).filter(|next| *next > from) {
            Some(next) => from = next,
            None => break,
        }
    }
    Ok(merge_rates(start_ms, end_ms, read))
}

/// `start_ms` to `end_ms`, both inclusive, cut into windows of at most [`FUNDING_WINDOW_MS`],
/// oldest first. Empty when the range is.
#[must_use]
pub fn funding_windows(start_ms: u64, end_ms: u64) -> Vec<(u64, u64)> {
    let mut windows = Vec::new();
    let mut from = start_ms;
    while from <= end_ms {
        let to = from.saturating_add(FUNDING_WINDOW_MS - 1).min(end_ms);
        windows.push((from, to));
        match to.checked_add(1) {
            Some(next) => from = next,
            None => break,
        }
    }
    windows
}

/// One perp's settlements read in windows, as one history: those inside the range, oldest first,
/// each settlement once.
#[must_use]
pub fn merge_rates(start_ms: u64, end_ms: u64, windows: Vec<Vec<FundingRate>>) -> Vec<FundingRate> {
    let mut rates: Vec<FundingRate> =
        windows.into_iter().flatten().filter(|rate| (start_ms..=end_ms).contains(&rate.time)).collect();
    rates.sort_by_key(|rate| rate.time);
    rates.dedup_by_key(|rate| rate.time);
    rates
}

/// One settlement of one perp.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FundingRate {
    /// The perp: `BTC`, or `xyz:XYZ100` on a HIP-3 dex.
    pub coin: String,
    /// The fraction of a position's value paid for the hour; positive, longs pay.
    pub funding_rate: Dec,
    /// The premium of the book over the oracle the rate came from.
    pub premium: Dec,
    /// Unix milliseconds, just past the hour.
    pub time: u64,
}

/// `{"type":"userFunding","user":..,"startTime":..}`, and `endTime` when given. Every dex's
/// perps answer together.
#[must_use]
pub fn user_funding_request(user: Address, start_ms: u64, end_ms: Option<u64>) -> String {
    let fields = window(("user", Json::String(user.to_hex())), start_ms, end_ms);
    info_request("userFunding", &fields)
}

/// An account's settlements from `start_ms`, oldest first, at most [`FUNDING_PAGE`] rows.
pub async fn user_funding(
    transport: &impl Transport,
    user: Address,
    start_ms: u64,
    end_ms: Option<u64>,
) -> Result<Vec<UserFunding>, ApiError> {
    info(transport, user_funding_request(user, start_ms, end_ms)).await
}

/// An account's settlements over a range, reading pages while each comes back full, at most
/// `pages` reads: oldest first, each position's settlement once.
pub async fn user_funding_range(
    transport: &impl Transport,
    user: Address,
    start_ms: u64,
    end_ms: u64,
    pages: usize,
) -> Result<Vec<UserFunding>, ApiError> {
    let mut rows: Vec<UserFunding> = Vec::new();
    let mut from = start_ms;
    for _ in 0..pages {
        let page = user_funding(transport, user, from, Some(end_ms)).await?;
        let next = next_page(from, &page);
        for row in page {
            if !rows.iter().any(|kept| kept.time == row.time && kept.delta.coin == row.delta.coin) {
                rows.push(row);
            }
        }
        match next {
            Some(start) if start <= end_ms => from = start,
            _ => break,
        }
    }
    // A stable sort: rows of one settlement keep the venue's order.
    rows.sort_by_key(|row| row.time);
    Ok(rows)
}

/// Where the page after `page` (read from `start_ms`) starts; `None` when `page` was not full. A
/// full page resumes at its last row's time, since other coins' rows may share it (every hash is
/// zero, so rows are told apart by coin and time), or a millisecond later if that would repeat it.
#[must_use]
pub fn next_page(start_ms: u64, page: &[UserFunding]) -> Option<u64> {
    if page.len() < FUNDING_PAGE {
        return None;
    }
    let last = page.iter().map(|row| row.time).max()?;
    match last > start_ms {
        true => Some(last),
        false => start_ms.checked_add(1),
    }
}

/// One settlement on one of an account's positions.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct UserFunding {
    /// Unix milliseconds, just past the hour.
    pub time: u64,
    /// All zeros on every funding row.
    pub hash: String,
    /// What the settlement did to the account.
    pub delta: FundingDelta,
}

/// One funding settlement on one position.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FundingDelta {
    /// `funding`.
    #[serde(rename = "type")]
    pub kind: String,
    /// `BTC`, or `xyz:XYZ100` on a HIP-3 dex.
    pub coin: String,
    /// What the account received, in the dex's collateral: negative, it paid.
    pub usdc: Dec,
    /// The position settled, signed.
    pub szi: Dec,
    /// The rate settled at (`fundingRate`), as a fraction of the position's value for the hour.
    pub funding_rate: Dec,
    /// How many samples the rate was averaged from (`nSamples`); `None` when the venue leaves it out.
    #[serde(default)]
    pub n_samples: Option<u32>,
}

/// `{"type":"predictedFundings"}`.
#[must_use]
pub fn predicted_fundings_request() -> String {
    info_request("predictedFundings", &[])
}

/// Each main-dex perp's next funding on each venue.
pub async fn predicted_fundings(transport: &impl Transport) -> Result<PredictedFundings, ApiError> {
    info(transport, predicted_fundings_request()).await
}

/// `predictedFundings`: for each main-dex perp, each venue's next funding, `null` where that venue
/// lists no such perp. Venues are named as sent: [`HL_PERP`], `BinPerp`, `BybitPerp`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct PredictedFundings(pub Vec<(String, Vec<VenueFunding>)>);

/// One venue's line for a coin: its name and its next funding, if it lists one.
pub type VenueFunding = (String, Option<PredictedFunding>);

impl PredictedFundings {
    /// The coins, in the order sent.
    pub fn coins(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(coin, _)| coin.as_str())
    }

    /// Every venue's line for `coin`.
    #[must_use]
    pub fn venues(&self, coin: &str) -> Option<&[VenueFunding]> {
        self.0.iter().find(|(listed, _)| listed == coin).map(|(_, venues)| venues.as_slice())
    }

    /// One venue's next funding for `coin`.
    #[must_use]
    pub fn get(&self, coin: &str, venue: &str) -> Option<&PredictedFunding> {
        self.venues(coin)?.iter().find(|(listed, _)| listed == venue)?.1.as_ref()
    }

    /// This venue's next funding for `coin`.
    #[must_use]
    pub fn hyperliquid(&self, coin: &str) -> Option<&PredictedFunding> {
        self.get(coin, HL_PERP)
    }
}

/// One venue's next funding for one perp.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PredictedFunding {
    /// Over the venue's own interval, never rescaled to an hour.
    pub funding_rate: Dec,
    /// Unix milliseconds, as the venue sends it. Binance's and Bybit's is their next settlement;
    /// Hyperliquid's own ([`HL_PERP`]) is the start of the current hour, the settlement already
    /// made, so take [`next_funding`] for when its next one is due.
    pub next_funding_time: u64,
    /// Left out by some venues on some perps.
    #[serde(default)]
    pub funding_interval_hours: Option<u32>,
}

impl PredictedFunding {
    /// The rate over one hour; `None` where the interval is not given.
    #[must_use]
    pub fn hourly(&self) -> Option<Dec> {
        let hours = self.funding_interval_hours.filter(|hours| *hours > 0)?;
        self.funding_rate.checked_div(Dec::from_int(i64::from(hours)), MAX_SCALE, Round::Nearest)
    }
}
