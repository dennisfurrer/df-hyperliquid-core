//! The explorer's answers, recorded from mainnet 2026-12-24: a block cut to three of its 63 transactions,
//! a transaction the venue refused, an address's two latest cut from 220, and what it says of a hash and
//! a block it does not have. Reads through a client run in the mocked journeys.

use super::*;
use crate::test_support::{Recorded, block_on};

const BLOCK: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/client/block_mainnet.json"));
const REFUSED: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/client/transaction_refused_mainnet.json"));

/// A block and a transaction read with the action as posted; a transaction the venue refused says why.
/// An error comes with HTTP 200 and is the venue's refusal, and an answer of another shape says so.
#[test]
fn a_block_and_a_transaction_read_and_an_error_is_a_refusal() {
    let wire = Recorded::answering(BLOCK);
    let block = block_on(super::block(&wire, 1_000_000_000)).unwrap();
    assert_eq!((block.height, block.num_txs, block.txs.len()), (1_000_000_000, 63, 3));
    let kinds: Vec<&str> = block.txs.iter().map(Transaction::kind).collect();
    assert_eq!(kinds, ["order", "order", "cancel"]);
    assert!(block.txs.iter().all(|tx| tx.block == block.height && tx.time == block.block_time && tx.error.is_none()));
    assert!(block.txs[0].action.compact().starts_with(r#"{"type":"order","orders":[{"a":55,"b":false,"p":"0.16669""#));
    assert_eq!(wire.sent(), [("/explorer".to_owned(), r#"{"type":"blockDetails","height":1000000000}"#.to_owned())]);

    let hash = "0xb14b5b0503332e36b2c504417cdb04020b6f00ea9e364d0855140657c2370821";
    let refused = block_on(transaction(&Recorded::answering(REFUSED), hash)).unwrap();
    assert_eq!((refused.kind(), refused.hash.as_str()), ("usdSend", hash));
    assert_eq!(refused.error.as_deref(), Some("Action disabled when unified account is active"));

    let unknown = Recorded::answering(r#"{"type":"error","message":"invalid block height: 0"}"#);
    let refusal = Err(ApiError::Refused("invalid block height: 0".to_owned()));
    assert_eq!(block_on(transaction(&unknown, &format!("0x{}", "0".repeat(64)))), refusal);
    let odd = block_on(user_transactions(&Recorded::answering("[]"), Address::ZERO));
    assert!(matches!(odd, Err(ApiError::Unreadable { path: "/explorer", .. })), "{odd:?}");
}
