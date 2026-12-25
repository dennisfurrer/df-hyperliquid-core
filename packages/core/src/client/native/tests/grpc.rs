//! The native gRPC stream: a refused connection, one that never answers, and, by hand with `DWELLIR_API_KEY` set, five
//! seconds of BTC's book from Dwellir (`cargo test -p df-hyperliquid-core --features grpc --lib --
//! --ignored dwellir_live --nocapture`). The key is read from the environment and never printed.

use std::time::{Duration, Instant};

use super::*;
use crate::grpc::{L2BookRequest, L2BookUpdate};

#[tokio::test]
async fn a_refused_connection_is_a_connection_error_worth_retrying() {
    let call = Call::new("127.0.0.1", 1, "/pkg.Service/Method", Vec::new());
    let error = Stream::open(&call).await.unwrap_err();
    assert!(matches!(error, GrpcError::Connection(_)), "{error}");
    assert!(error.resubscribe());
}

/// The clock is paused: it jumps to the timeout once nothing else is left to do.
#[tokio::test(start_paused = true)]
async fn a_server_that_never_answers_the_handshake_is_given_up_on() {
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let call = Call::new("127.0.0.1", silent.local_addr().unwrap().port(), "/pkg.Service/Method", Vec::new());
    let error = Stream::open(&call).await.unwrap_err();
    assert_eq!(error, GrpcError::Connection("connect: no answer in time".to_owned()));
}

#[tokio::test]
#[ignore = "streams from Dwellir's mainnet gRPC; needs DWELLIR_API_KEY"]
async fn dwellir_live_l2_book() {
    let Ok(key) = std::env::var("DWELLIR_API_KEY") else {
        eprintln!("DWELLIR_API_KEY is not set; skipped");
        return;
    };
    let mut stream = Stream::open(&Call::l2_book(&key, &L2BookRequest::new("BTC"))).await.unwrap();
    let started = Instant::now();
    let end = tokio::time::Instant::from_std(started + Duration::from_secs(5));
    let mut books: Vec<L2BookUpdate> = Vec::new();
    while let Ok(update) = tokio::time::timeout_at(end, stream.next_as::<L2BookUpdate>()).await {
        books.push(update.unwrap().unwrap());
    }
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap();
    let tenths = u64::try_from(books.len()).unwrap() * 10_000 / elapsed_ms;
    let levels: Vec<(usize, usize)> =
        books.iter().map(|update| (update.book.bids.len(), update.book.asks.len())).collect();
    eprintln!(
        "{} books in {elapsed_ms} ms, {}.{} a second; levels a side from {:?} to {:?}",
        books.len(),
        tenths / 10,
        tenths % 10,
        levels.iter().min(),
        levels.iter().max()
    );
    assert!(books.len() >= 10, "{} books", books.len());
    assert!(books.iter().all(|update| update.book.coin == "BTC" && update.book.bids[0].px < update.book.asks[0].px));
    assert!(books.windows(2).all(|pair| pair[1].block_number >= pair[0].block_number));
    assert!(levels.iter().all(|&(bids, asks)| bids == 20 && asks == 20));
}
