//! Streams BTC's book from Dwellir over gRPC (`StreamL2Book`) for a number of seconds, then prints
//! how many books came a second and how many levels each had:
//! `DWELLIR_API_KEY=... cargo run -p df-hyperliquid-core --release --features grpc --example dwellir_book -- 10`.
//! The key is read from the environment and never printed.

use std::error::Error;
use std::time::{Duration, Instant};

use df_hyperliquid_core::client::native::grpc::Stream;
use df_hyperliquid_core::grpc::{Call, L2BookRequest, L2BookUpdate};
use tokio::time::timeout_at;

const COIN: &str = "BTC";
const DEFAULT_SECONDS: u64 = 10;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let key = std::env::var("DWELLIR_API_KEY").map_err(|_| "set DWELLIR_API_KEY")?;
    let seconds = match std::env::args().nth(1) {
        Some(text) => text.parse::<u64>().map_err(|_| "the first argument is a number of seconds")?,
        None => DEFAULT_SECONDS,
    };

    let opened = Instant::now();
    let mut stream = Stream::open(&Call::l2_book(&key, &L2BookRequest::new(COIN))).await?;
    println!("connected in {} ms", opened.elapsed().as_millis());

    let started = Instant::now();
    let end = tokio::time::Instant::from_std(started + Duration::from_secs(seconds));
    let (mut books, mut skipped) = (0u64, 0u64);
    let (mut fewest, mut most) = (usize::MAX, 0usize);
    let mut last_block: Option<u64> = None;
    let mut last: Option<L2BookUpdate> = None;
    loop {
        let update = match timeout_at(end, stream.next_as::<L2BookUpdate>()).await {
            Err(_) => break,
            Ok(Ok(Some(update))) => update,
            Ok(Ok(None)) => {
                println!("the server ended the call");
                break;
            }
            Ok(Err(error)) => {
                println!("the call ended: {error} (make it again: {})", error.resubscribe());
                break;
            }
        };
        if books == 0 {
            println!("first book after {} ms", started.elapsed().as_millis());
        }
        books += 1;
        let levels = update.book.bids.len().min(update.book.asks.len());
        fewest = fewest.min(levels);
        most = most.max(update.book.bids.len().max(update.book.asks.len()));
        if let Some(previous) = last_block {
            skipped += update.block_number.saturating_sub(previous).saturating_sub(1);
        }
        last_block = Some(update.block_number);
        last = Some(update);
    }

    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX).max(1);
    let tenths = books * 10_000 / elapsed_ms;
    println!("{books} books in {elapsed_ms} ms: {}.{} a second", tenths / 10, tenths % 10);
    if books > 0 {
        println!("levels a side: {fewest} to {most}; blocks skipped between books: {skipped}");
    }
    if let Some(update) = last {
        let (bid, ask) = update.book.touch();
        let show = |price: Option<_>| price.map_or_else(|| "none".to_owned(), |price| format!("{price}"));
        println!("last: block {}, bid {}, ask {}", update.block_number, show(bid), show(ask));
    }
    Ok(())
}
