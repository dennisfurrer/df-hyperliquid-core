//! `userBorrowLendInterest`: the interest an account paid and earned on each token it borrowed or
//! supplied, a row a token an hour. The docs do not list it; the shape is what mainnet answered on
//! 2026-12-24.

use crate::client::{ApiError, Transport, info, info_request};
use crate::utils::{Address, Dec, Json};
use serde::Deserialize;

/// `{"type":"userBorrowLendInterest","user":..,"startTime":..,"endTime"?:..}`, times in milliseconds.
#[must_use]
pub fn user_interest_request(user: Address, start_time: u64, end_time: Option<u64>) -> String {
    let number = |time: u64| Json::Number(time.to_string());
    let mut fields = vec![("user", Json::String(user.to_hex())), ("startTime", number(start_time))];
    if let Some(end_time) = end_time {
        fields.push(("endTime", number(end_time)));
    }
    info_request("userBorrowLendInterest", &fields)
}

/// `user`'s interest from `start_time` until `end_time`, or now, oldest first.
pub async fn user_interest(
    transport: &impl Transport,
    user: Address,
    start_time: u64,
    end_time: Option<u64>,
) -> Result<Vec<Interest>, ApiError> {
    info(transport, user_interest_request(user, start_time, end_time)).await
}

/// One token's interest over an hour.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Interest {
    /// When it was charged, milliseconds.
    pub time: u64,
    /// The token's name, `USDC`.
    pub token: String,
    /// What borrowing it cost, in the token.
    pub borrow: Dec,
    /// What supplying it earned, in the token.
    pub supply: Dec,
}
