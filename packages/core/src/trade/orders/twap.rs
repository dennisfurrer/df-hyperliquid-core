//! TWAP: the venue slices an order into smaller ones over 5 minutes to 7 days, thirty seconds apart
//! or, for a small total over a long time, further. It may wait for the mark to reach a price, and
//! hold every slice to a worst price. `twapOrder` and `twapCancel` carry no builder: the slices
//! cannot name one.

use crate::trade::error::TradeError;
use crate::trade::orders::Side;
use crate::trade::ticket::{Amount, Market, Refusal, at_least, positive};
use crate::utils::sign::{L1Action, Map, Value};
use crate::utils::{Asset, Dec};
use serde::{Deserialize, Deserializer};

/// The least a TWAP may total, in the quote: the venue's order types page.
pub const MINIMUM_TWAP_VALUE: Dec = Dec::from_int(100);

/// `twapOrder`: the venue slices `size` into orders spread over `minutes`. Prices go on the wire
/// exactly as given, so put them on the asset's grid first ([`crate::utils::Grid`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Twap {
    asset: Asset,
    side: Side,
    size: Dec,
    reduce_only: bool,
    minutes: u32,
    randomize: bool,
    start: Option<TwapStart>,
    worst: Option<Dec>,
}

/// The mark price a TWAP waits for before its first slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TwapStart {
    /// Once the mark is above this price.
    Above(Dec),
    /// Once the mark is below this price.
    Below(Dec),
}

impl TwapStart {
    /// The price waited for.
    #[must_use]
    pub const fn price(self) -> Dec {
        match self {
            TwapStart::Above(price) | TwapStart::Below(price) => price,
        }
    }

    /// `{p, a}`: the price, and whether the mark must be above it.
    fn wire(self) -> Map {
        Map::new().put("p", self.price().to_wire()).put("a", matches!(self, TwapStart::Above(_)))
    }
}

/// From the `{"px":"252.0","above":true}` the venue shows a waiting TWAP with.
impl<'de> Deserialize<'de> for TwapStart {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Trigger {
            px: Dec,
            above: bool,
        }
        let Trigger { px, above } = Trigger::deserialize(deserializer)?;
        Ok(if above { TwapStart::Above(px) } else { TwapStart::Below(px) })
    }
}

impl Twap {
    /// The shortest a TWAP runs, in minutes.
    pub const MIN_MINUTES: u32 = 5;
    /// The longest a TWAP runs, in minutes: seven days.
    pub const MAX_MINUTES: u32 = 10_080;

    /// `size` already cut to the asset's size decimals.
    pub fn new(asset: Asset, side: Side, size: Dec, minutes: u32) -> Result<Twap, TradeError> {
        if !(Twap::MIN_MINUTES..=Twap::MAX_MINUTES).contains(&minutes) {
            return Err(TradeError::TwapMinutes(minutes));
        }
        Ok(Twap { asset, side, size, reduce_only: false, minutes, randomize: false, start: None, worst: None })
    }

    /// Only ever shrinks the position.
    #[must_use]
    pub const fn reduce_only(mut self) -> Twap {
        self.reduce_only = true;
        self
    }

    /// Lets the venue vary each slice's size.
    #[must_use]
    pub const fn randomized(mut self) -> Twap {
        self.randomize = true;
        self
    }

    /// Waits for the mark to reach a price before the first slice. Its time starts then.
    pub fn starting(mut self, start: TwapStart) -> Result<Twap, TradeError> {
        self.start = match start.price().is_positive() {
            true => Some(start),
            false => return Err(TradeError::NoPrice(start.price())),
        };
        Ok(self)
    }

    /// No slice fills at a price worse than `price`: above it for a buy, below it for a sell. What
    /// does not fill for it is made up by later slices, or not at all.
    pub fn no_worse_than(mut self, price: Dec) -> Result<Twap, TradeError> {
        self.worst = match price.is_positive() {
            true => Some(price),
            false => return Err(TradeError::NoPrice(price)),
        };
        Ok(self)
    }

    /// The asset id.
    #[must_use]
    pub const fn asset(&self) -> Asset {
        self.asset
    }

    /// The price the mark must reach before it starts; `None` to start at once.
    #[must_use]
    pub const fn start(&self) -> Option<TwapStart> {
        self.start
    }

    /// The worst price a slice fills at; `None` for no bound but the venue's 3% a slice.
    #[must_use]
    pub const fn worst_price(&self) -> Option<Dec> {
        self.worst
    }

    /// `{t, s}`: the start and the worst price, `null` for the one there is none of. `None` for
    /// neither: the venue takes the action without the key.
    fn details(&self) -> Option<Map> {
        if self.start.is_none() && self.worst.is_none() {
            return None;
        }
        let start = self.start.map_or(Value::Nil, |start| Value::from(start.wire()));
        let worst = self.worst.map_or(Value::Nil, |price| Value::from(price.to_wire()));
        Some(Map::new().put("t", start).put("s", worst))
    }
}

impl L1Action for Twap {
    fn action(&self) -> Map {
        Map::new()
            .put("type", "twapOrder")
            .put(
                "twap",
                Map::new()
                    .put("a", self.asset)
                    .put("b", self.side.is_buy())
                    .put("s", self.size.to_wire())
                    .put("r", self.reduce_only)
                    .put("m", self.minutes)
                    .put("t", self.randomize),
            )
            .put_some("details", self.details())
    }
}

/// `twapCancel`, flat: `{type, a, t}`, `t` the id the venue gave the TWAP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TwapCancel {
    asset: Asset,
    twap: u64,
}

impl TwapCancel {
    /// Stops the TWAP on `asset` with the id `twap` the venue gave it.
    #[must_use]
    pub const fn new(asset: Asset, twap: u64) -> TwapCancel {
        TwapCancel { asset, twap }
    }

    /// The asset id.
    #[must_use]
    pub const fn asset(&self) -> Asset {
        self.asset
    }
}

impl L1Action for TwapCancel {
    fn action(&self) -> Map {
        Map::new().put("type", "twapCancel").put("a", self.asset).put("t", self.twap)
    }
}

/// A TWAP: the venue slices it into orders spread over `minutes`. `reference` prices a notional and
/// the venue's minimum. A start price and a worst price go on the [`Twap`] made from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TwapIntent {
    /// Buy or sell.
    pub side: Side,
    /// A size, or a notional sized at `reference`.
    pub amount: Amount,
    /// How long it runs, [`Twap::MIN_MINUTES`] to [`Twap::MAX_MINUTES`].
    pub minutes: u32,
    /// Whether the venue varies each slice's size.
    pub randomize: bool,
    /// Whether its slices may only reduce a position.
    pub reduce_only: bool,
    /// The mid or else the mark, which prices a notional and the minimum; `None` when not given.
    pub reference: Option<Dec>,
}

impl TwapIntent {
    /// Not randomized, not reduce only, and with no reference price.
    #[must_use]
    pub const fn new(side: Side, amount: Amount, minutes: u32) -> TwapIntent {
        TwapIntent { side, amount, minutes, randomize: false, reduce_only: false, reference: None }
    }

    /// Priced at `reference`, the mid or else the mark.
    #[must_use]
    pub const fn at(mut self, reference: Dec) -> TwapIntent {
        self.reference = Some(reference);
        self
    }
}

/// A `twapOrder`. It carries no builder: the venue gives it no field for one.
pub fn twap(market: &Market, intent: &TwapIntent) -> Result<Twap, Refusal> {
    if market.is_spot() && intent.reduce_only {
        return Err(Refusal::Spot("reduce only"));
    }
    let size = match (intent.amount, intent.reference) {
        (Amount::Notional(_), None) => return Err(Refusal::NoReference),
        (amount, Some(reference)) => amount.size_on(market.grid(), positive(reference, "a reference price")?)?,
        (Amount::Size(size), None) => {
            let size = positive(size, "a size")?;
            market.grid().size(size).ok_or(Refusal::Trade(TradeError::NoSize(size)))?
        }
    };
    if let Some(reference) = intent.reference {
        at_least(size, reference, MINIMUM_TWAP_VALUE)?;
    }
    let twap = Twap::new(market.asset(), intent.side, size, intent.minutes)?;
    let twap = match intent.reduce_only {
        true => twap.reduce_only(),
        false => twap,
    };
    Ok(match intent.randomize {
        true => twap.randomized(),
        false => twap,
    })
}

#[cfg(test)]
#[path = "tests/twap.rs"]
mod tests;
