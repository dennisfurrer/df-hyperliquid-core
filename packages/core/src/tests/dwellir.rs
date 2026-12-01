//! Dwellir's URLs: the key in the path, and nothing in the key that could change the path.

use super::*;

#[test]
fn the_key_goes_in_the_path() {
    assert_eq!(book_ws_url("abc-123_X"), "wss://api-hyperliquid-mainnet-orderbook.n.dwellir.com/abc-123_X/ws");
    assert_eq!(info_url("abc-123"), "https://api-hyperliquid-mainnet-info.n.dwellir.com/abc-123/info");
}

#[test]
fn a_key_cannot_change_the_path() {
    assert_eq!(book_ws_url(" a/../b?c#d \n"), "wss://api-hyperliquid-mainnet-orderbook.n.dwellir.com/abcd/ws");
    assert_eq!(info_url("x%2Fy"), "https://api-hyperliquid-mainnet-info.n.dwellir.com/x2Fy/info");
}

/// Dwellir's websocket sends the venue's own frames: its `l2Book` reads as the venue's would.
#[test]
fn the_book_websocket_frames_read_as_the_venue_s() {
    use crate::live::{Frame, decode};
    use crate::utils::Json;
    const FRAMES: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/dwellir/ws.json"));
    let manifest = Json::parse(FRAMES).unwrap();
    let frames: Vec<&str> = manifest
        .get("l2Book")
        .and_then(|book| book.get("frames"))
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .map(|frame| frame.as_str().unwrap())
        .collect();
    assert!(matches!(decode(frames[0]).unwrap(), Frame::Ack(_)), "{}", frames[0]);
    for text in &frames[1..] {
        let Frame::Book(book) = decode(text).unwrap() else { panic!("a book: {text}") };
        assert_eq!(book.coin, "BTC");
        assert_eq!((book.bids.len(), book.asks.len()), (20, 20));
        assert!(book.bids[0].px < book.asks[0].px);
    }
}
