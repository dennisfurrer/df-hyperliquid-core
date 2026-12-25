//! Gossip priority: three auctions, each for a place at the head of the queue in which a node sends
//! its peers new transactions and blocks. A slot goes to an IP address for three minutes, slot 0 ahead
//! of 1 and 1 ahead of 2, on nodes that honour it. Every auction starts at ten times what the slot
//! last went for and falls to 0.1 HYPE. It speeds up reading from a node of one's own, not sending
//! ([`PriorityRate`](crate::trade::PriorityRate) does that).
//!
//! [`gossip_root_ips`] lists peers such a node can start from.

use std::net::{IpAddr, Ipv6Addr};

use crate::account::{ActionKind, Signers};
use crate::client::{ApiError, Transport, info, info_request};
use crate::deploy::GasAuction;
use crate::utils::sign::{L1Action, Map};
use crate::utils::{BadUnits, Dec, HYPE_DECIMALS, exact_units};
use serde::Deserialize;

/// How many slots are auctioned.
pub const GOSSIP_SLOTS: u8 = 3;

/// The least a slot goes for, in HYPE.
pub const LEAST_GOSSIP_BID: Dec = Dec::lit::<1>(1);

/// Why the venue would not take a bid.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BadBid {
    /// A slot other than 0, 1 or 2; the slot given.
    #[error("the gossip slots are 0, 1 and 2, not {0}")]
    Slot(u8),
    /// Less than [`LEAST_GOSSIP_BID`]; the HYPE given.
    #[error("a gossip slot goes for at least {LEAST_GOSSIP_BID} HYPE, not {0}")]
    TooLow(Dec),
    /// An IPv6 address, which the venue does not read ("Failed to parse ip"); the address given.
    #[error("a gossip slot is for an IPv4 address, not {0}")]
    Ipv6(Ipv6Addr),
    /// More than eight decimal places.
    #[error(transparent)]
    Units(#[from] BadUnits),
}

/// `gossipPriorityBid`: `{type, slotId, ip, maxGas}`, `maxGas` in hundred-millionths of HYPE. Paid from
/// the spot balance and burned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GossipPriorityBid {
    slot: u8,
    ip: IpAddr,
    max_gas: u64,
}

impl GossipPriorityBid {
    /// L1: an agent may sign it for its master.
    pub const KEY: Signers = ActionKind::GossipPriorityBid.signers();

    /// Takes `slot` for `ip` at the auction's price now, if that is at most `most` HYPE. The address
    /// must be the one the sending node sees, IPv4, and need not be the bidder's own.
    pub fn new(slot: u8, ip: IpAddr, most: Dec) -> Result<GossipPriorityBid, BadBid> {
        if slot >= GOSSIP_SLOTS {
            return Err(BadBid::Slot(slot));
        }
        if let IpAddr::V6(ip) = ip {
            return Err(BadBid::Ipv6(ip));
        }
        if most < LEAST_GOSSIP_BID {
            return Err(BadBid::TooLow(most));
        }
        Ok(GossipPriorityBid { slot, ip, max_gas: exact_units(most, HYPE_DECIMALS)? })
    }
}

impl L1Action for GossipPriorityBid {
    fn action(&self) -> Map {
        Map::new()
            .put("type", "gossipPriorityBid")
            .put("slotId", u64::from(self.slot))
            .put("ip", self.ip.to_string())
            .put("maxGas", self.max_gas)
    }
}

/// `{"type":"gossipPriorityAuctionStatus"}`.
#[must_use]
pub fn gossip_priority_request() -> String {
    info_request("gossipPriorityAuctionStatus", &[])
}

/// Who has each slot now, and what each goes for next.
pub async fn gossip_priority(transport: &impl Transport) -> Result<GossipPriority, ApiError> {
    info(transport, gossip_priority_request()).await
}

/// `{"type":"gossipRootIps"}`.
#[must_use]
pub fn gossip_root_ips_request() -> String {
    info_request("gossipRootIps", &[])
}

/// The addresses of peers a node can start from. The docs do not list the read.
pub async fn gossip_root_ips(transport: &impl Transport) -> Result<Vec<IpAddr>, ApiError> {
    info(transport, gossip_root_ips_request()).await
}

/// The slots, lowest first in both lists. The venue answers them as a pair.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "(Vec<Option<IpAddr>>, Vec<GasAuction>)")]
#[non_exhaustive]
pub struct GossipPriority {
    /// The address that has each slot for this round; `None` for a slot no one took.
    pub holders: Vec<Option<IpAddr>>,
    /// This round's auction for each slot, which decides who has it next round.
    pub auctions: Vec<GasAuction>,
}

impl From<(Vec<Option<IpAddr>>, Vec<GasAuction>)> for GossipPriority {
    fn from((holders, auctions): (Vec<Option<IpAddr>>, Vec<GasAuction>)) -> GossipPriority {
        GossipPriority { holders, auctions }
    }
}

#[cfg(test)]
#[path = "tests/gossip.rs"]
mod tests;
