//! A few reads send a number as a bare JSON float rather than a decimal
//! string: `vaultDetails` writes `"apr":0.037456007367970744`. serde_json
//! would put that through an f64 and keep whatever digits came back out; this
//! reads the text the venue wrote instead.

use std::fmt;

use serde::{Deserialize, Deserializer, de};
use serde_json::value::RawValue;

use crate::utils::dec::{Dec, MAX_SCALE};

/// A number exactly as the venue wrote it, float or string. No f64 holds it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Figure(String);

impl Figure {
    /// The digits as written: `0.037456007367970744`, `1e-7`, `0.0`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The value, an exponent applied exactly. Past eighteen places it is the
    /// nearest at eighteen; `None` past what a [`Dec`] counts.
    #[must_use]
    pub fn to_dec(&self) -> Option<Dec> {
        let (mantissa, exponent) = match self.0.split_once(['e', 'E']) {
            Some((mantissa, exponent)) => (mantissa, exponent.parse::<i64>().ok()?),
            None => (self.0.as_str(), 0),
        };
        let (negative, body) = match mantissa.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, mantissa.strip_prefix('+').unwrap_or(mantissa)),
        };
        let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
        let digits = whole.len().checked_add(fraction.len()).filter(|digits| *digits > 0)?;
        // Where the last digit sits behind the point once the exponent is applied, and how many of
        // the digits fall within eighteen places; the first past them rounds, so it is done once.
        let places = i64::try_from(fraction.len()).ok()?.checked_sub(exponent)?;
        let kept = i64::try_from(digits).ok()?.checked_sub(places.saturating_sub(i64::from(MAX_SCALE)).max(0))?;
        let (mut units, mut up) = (0i128, false);
        for (at, digit) in (0i64..).zip(whole.bytes().chain(fraction.bytes())) {
            let digit = Some(digit).filter(u8::is_ascii_digit)? - b'0';
            if at < kept {
                units = units.checked_mul(10)?.checked_add(i128::from(digit))?;
            } else if at == kept {
                up = digit >= 5;
            }
        }
        let units = units.checked_add(i128::from(up))?;
        let units = if negative { -units } else { units };
        if units == 0 {
            return Some(Dec::ZERO);
        }
        match u32::try_from(places) {
            Ok(places) => Dec::new(units, places.min(MAX_SCALE)),
            Err(_) if places > 0 => Dec::new(units, MAX_SCALE),
            Err(_) => Dec::new(units.checked_mul(10i128.checked_pow(u32::try_from(places.unsigned_abs()).ok()?)?)?, 0),
        }
    }

    fn read(text: &str) -> Option<Figure> {
        match text.strip_prefix('"') {
            Some(_) => serde_json::from_str::<String>(text).ok().filter(|inner| is_number(inner)).map(Figure),
            None => is_number(text).then(|| Figure(text.to_owned())),
        }
    }
}

/// Digits with at most one point among them, a sign before them and an exponent after them.
fn is_number(text: &str) -> bool {
    let unsigned = |text: &'_ str| text.strip_prefix(['+', '-']).map_or(text.len(), str::len);
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    let (mantissa, exponent) = text.split_once(['e', 'E']).map_or((text, None), |(head, tail)| (head, Some(tail)));
    let mantissa = &mantissa[mantissa.len() - unsigned(mantissa)..];
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let power = |power: &str| unsigned(power) > 0 && digits(&power[power.len() - unsigned(power)..]);
    whole.len() + fraction.len() > 0 && digits(whole) && digits(fraction) && exponent.is_none_or(power)
}

impl fmt::Display for Figure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// From the raw JSON text, so it reads only through `serde_json::from_str`
/// (which is how `info` reads), not through a `serde_json::Value`.
impl<'de> Deserialize<'de> for Figure {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        Figure::read(raw.get().trim()).ok_or_else(|| de::Error::custom(format!("`{}` is not a number", raw.get())))
    }
}

#[cfg(test)]
#[path = "tests/figure.rs"]
mod tests;
