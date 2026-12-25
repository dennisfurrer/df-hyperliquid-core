//! The L1 itself through the [`Client`]: its clock, its explorer, the auctions for a place at the head of a
//! node's gossip queue, and the peers a node starts from.

use df_hyperliquid_core::client::explorer::{self, Transaction};
use df_hyperliquid_core::client::gossip::{GossipPriorityBid, gossip_priority, gossip_root_ips};
use df_hyperliquid_core::client::status::exchange_status;
use df_hyperliquid_core::client::{ApiError, TransportError};
use df_hyperliquid_core::utils::{Address, Json};
use df_hyperliquid_core::{Client, Network};

use crate::support::venue::Venue;
use crate::support::{clock, key};

const REFUSED: &str = "0xb14b5b0503332e36b2c504417cdb04020b6f00ea9e364d0855140657c2370821";

fn compact(reads: &[Json]) -> Vec<String> {
    reads.iter().map(Json::compact).collect()
}

/// An action the venue refused is looked up by its hash, its block and its sender's latest beside it. Each
/// weighs 40 of the same minute as every other read, so the 25th is held back.
#[tokio::test]
async fn a_refused_action_is_explained_by_the_explorer_which_counts_like_any_read() {
    let venue = Venue::mainnet()
        .info("txDetails", "client/transaction_refused_mainnet.json")
        .info("blockDetails", "client/block_mainnet.json")
        .info("userDetails", "client/user_transactions_mainnet.json");
    let client = Client::reader(venue, Network::Mainnet, clock);

    let refused = explorer::transaction(&client, REFUSED).await.unwrap();
    assert_eq!(refused.error.as_deref(), Some("Action disabled when unified account is active"));
    let block = explorer::block(&client, 1_000_000_000).await.unwrap();
    assert_eq!((block.num_txs, block.txs.len()), (63, 3), "the recording is cut to three");
    let sender: Address = "0x0000000000000000000000000000000000000001".parse().unwrap();
    let latest = explorer::user_transactions(&client, sender).await.unwrap();
    assert_eq!(latest.iter().map(Transaction::kind).collect::<Vec<_>>(), ["usdSend", "sendAsset"]);

    assert_eq!(
        compact(&client.http().reads()),
        [
            format!(r#"{{"type":"txDetails","hash":"{REFUSED}"}}"#),
            r#"{"type":"blockDetails","height":1000000000}"#.to_owned(),
            format!(r#"{{"type":"userDetails","user":"{}"}}"#, sender.to_hex()),
        ]
    );
    assert_eq!(client.spent().minute, 120);
    for _ in 3..24 {
        explorer::block(&client, 1_000_000_000).await.unwrap();
    }
    let held = explorer::block(&client, 1_000_000_000).await;
    assert!(matches!(held, Err(ApiError::Transport(TransportError::RateLimited { .. }))), "{held:?}");
}

/// A program whose clock runs six seconds behind gives its orders five seconds: every one would be refused
/// as expired. The venue's clock shows it.
#[tokio::test]
async fn a_clock_that_would_expire_every_order_shows_against_the_venue_s() {
    fn late() -> u64 {
        1_798_150_382_614
    }
    let venue = Venue::mainnet().info("exchangeStatus", "client/exchange_status_mainnet.json");
    let client = Client::reader(venue, Network::Mainnet, late);
    let asked = late();
    let status = exchange_status(&client).await.unwrap();
    assert_eq!(status.ahead_ms(asked, late()), 6_000);
    assert_eq!(compact(&client.http().reads()), [r#"{"type":"exchangeStatus"}"#]);
}

/// The free slot is bid for at what it goes for now, and the bid is an L1 action the agent may sign.
#[tokio::test]
async fn a_free_gossip_slot_is_bid_for_at_its_price_now() {
    let venue = Venue::mainnet()
        .info("gossipPriorityAuctionStatus", "client/gossip_priority_mainnet.json")
        .info("gossipRootIps", "client/gossip_root_ips_mainnet.json")
        .exchange("default")
        .signed_by(key().address());
    let client = Client::new(venue, Network::Mainnet, clock, key());

    let priority = gossip_priority(&client).await.unwrap();
    let free = priority.holders.iter().position(Option::is_none).unwrap();
    let price = priority.auctions[free].current_gas.unwrap();
    let own_node = "203.0.113.7".parse().unwrap();
    let bid = GossipPriorityBid::new(u8::try_from(free).unwrap(), own_node, price).unwrap();
    client.send(&bid).await.unwrap();
    assert_eq!(gossip_root_ips(&client).await.unwrap().len(), 3);

    let [sent] = client.http().actions().try_into().unwrap();
    assert_eq!(
        sent.action.compact(),
        r#"{"type":"gossipPriorityBid","slotId":1,"ip":"203.0.113.7","maxGas":10000000}"#
    );
}
