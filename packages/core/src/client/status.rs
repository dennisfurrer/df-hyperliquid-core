//! `exchangeStatus`: the venue's clock, and anything it says of its own state. An action's expiry
//! ([`Client::expiring_after`](crate::Client::expiring_after)) is set from this program's clock and
//! judged by the venue's, so a program that sets one checks that the two agree.

use crate::client::{ApiError, Transport, info, info_request};
use crate::utils::Json;
use serde::Deserialize;

/// `{"type":"exchangeStatus"}`.
#[must_use]
pub fn exchange_status_request() -> String {
    info_request("exchangeStatus", &[])
}

/// Weighs 2.
pub async fn exchange_status(transport: &impl Transport) -> Result<ExchangeStatus, ApiError> {
    info(transport, exchange_status_request()).await
}

/// `exchangeStatus`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ExchangeStatus {
    /// The venue's time when it answered, unix milliseconds.
    pub time: u64,
    /// `specialStatuses`, as written: `None` on both networks on 2026-12-24, and the docs do not list
    /// the read.
    #[serde(default)]
    pub special_statuses: Option<Json>,
}

impl ExchangeStatus {
    /// How far the venue's clock is ahead of the one that read `asked` just before the read and `answered`
    /// just after it, milliseconds; below zero when it is behind. Exact to half the time between the two.
    #[must_use]
    pub fn ahead_ms(&self, asked: u64, answered: u64) -> i64 {
        let halfway = asked.midpoint(answered);
        i64::try_from(self.time.abs_diff(halfway)).map_or(i64::MAX, |apart| match self.time < halfway {
            true => -apart,
            false => apart,
        })
    }
}

#[cfg(test)]
#[path = "tests/status.rs"]
mod tests;
