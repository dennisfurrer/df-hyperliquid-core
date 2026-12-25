//! What a gossip bid is refused for, and the auctions as mainnet answered them, 2026-12-24: slot 0 held
//! and falling from 10.36 HYPE, the other two free at the least.

use super::*;

const PRIORITY: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/client/gossip_priority_mainnet.json"));

fn dec(text: &str) -> Dec {
    text.parse().unwrap()
}

/// Three slots, 0.1 HYPE at the least, IPv4 alone: testnet refused `::1` with "Failed to parse ip" and
/// slot 100 with "Invalid gossip priority gas auction slot".
#[test]
fn a_bid_is_for_one_of_three_slots_an_ipv4_address_and_at_least_a_tenth() {
    let v4: IpAddr = "203.0.113.7".parse().unwrap();
    let bid = |slot, ip: &str, most| GossipPriorityBid::new(slot, ip.parse().unwrap(), dec(most));
    assert!((0..3).all(|slot| bid(slot, "203.0.113.7", "0.1").is_ok()));
    assert_eq!(bid(3, "203.0.113.7", "1"), Err(BadBid::Slot(3)));
    assert_eq!(bid(0, "::1", "1"), Err(BadBid::Ipv6("::1".parse().unwrap())));
    assert_eq!(GossipPriorityBid::new(0, v4, dec("0.09")), Err(BadBid::TooLow(dec("0.09"))));
    assert!(matches!(GossipPriorityBid::new(0, v4, dec("1.000000001")), Err(BadBid::Units(_))));
}

#[test]
fn each_slot_reads_with_who_holds_it_and_what_it_goes_for() {
    let priority: GossipPriority = serde_json::from_str(PRIORITY).unwrap();
    assert_eq!(priority.holders, [Some("13.158.244.192".parse().unwrap()), None, None]);
    let prices: Vec<Option<Dec>> = priority.auctions.iter().map(|auction| auction.current_gas).collect();
    assert_eq!(prices, [Some(dec("5.37748539")), Some(LEAST_GOSSIP_BID), Some(LEAST_GOSSIP_BID)]);
    assert_eq!(priority.auctions[0].duration_seconds, 180);
}
