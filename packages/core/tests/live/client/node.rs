//! The venue's clock, the L1's own explorer, and what a node's operator reads, from mainnet.

use df_hyperliquid_core::client::ApiError;
use df_hyperliquid_core::client::explorer::{block, transaction, user_transactions};
use df_hyperliquid_core::client::gossip::{GOSSIP_SLOTS, LEAST_GOSSIP_BID, gossip_priority, gossip_root_ips};
use df_hyperliquid_core::client::native::clock;
use df_hyperliquid_core::client::status::exchange_status;

use crate::tap::{reader, same_shape};

/// The recorded `usdSend` a unified account had refused.
const REFUSED: &str = "0xb14b5b0503332e36b2c504417cdb04020b6f00ea9e364d0855140657c2370821";

/// The recorded block and refused transaction, as they stand for good, and an address's latest.
#[tokio::test]
#[ignore = "mainnet"]
async fn the_explorer_answers_for_a_block_a_transaction_and_an_address() {
    let client = reader();
    let billionth = block(&client, 1_000_000_000).await.unwrap();
    assert_eq!((billionth.height, billionth.num_txs, billionth.txs.len()), (1_000_000_000, 63, 63));
    let refused = transaction(&client, REFUSED).await.unwrap();
    assert_eq!(refused.error.as_deref(), Some("Action disabled when unified account is active"));
    same_shape(&client, "client/transaction_refused_mainnet.json");
    let latest = user_transactions(&client, refused.user).await.unwrap();
    assert!(latest.iter().all(|tx| tx.user == refused.user) && !latest.is_empty());
    let unknown = transaction(&client, &format!("0x{}", "0".repeat(64))).await;
    assert!(matches!(unknown, Err(ApiError::Refused(_))), "{unknown:?}");
}

/// This machine's clock is set by the network too, so the two agree to within a slow answer.
#[tokio::test]
#[ignore = "mainnet"]
async fn the_venue_s_clock_agrees_with_this_one() {
    let client = reader();
    let asked = clock();
    let status = exchange_status(&client).await.unwrap();
    let (answered, ahead) = (clock(), |answered| status.ahead_ms(asked, answered));
    assert!(ahead(answered).unsigned_abs() < 5_000 + (answered - asked), "{} ms", ahead(answered));
    same_shape(&client, "client/exchange_status_mainnet.json");
}

#[tokio::test]
#[ignore = "mainnet"]
async fn the_gossip_auctions_and_the_root_peers_read() {
    let client = reader();
    let priority = gossip_priority(&client).await.unwrap();
    assert_eq!(
        (priority.holders.len(), priority.auctions.len()),
        (usize::from(GOSSIP_SLOTS), usize::from(GOSSIP_SLOTS))
    );
    assert!(priority.auctions.iter().filter_map(|slot| slot.current_gas).all(|gas| gas >= LEAST_GOSSIP_BID));
    same_shape(&client, "client/gossip_priority_mainnet.json");
    assert!(!gossip_root_ips(&client).await.unwrap().is_empty());
    same_shape(&client, "client/gossip_root_ips_mainnet.json");
}
