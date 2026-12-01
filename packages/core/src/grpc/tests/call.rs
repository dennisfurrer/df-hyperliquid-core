//! Each Dwellir call's path, key header and request bytes, against the proto's field numbers.

use super::*;
use crate::grpc::proto::{Field, Reader};

const USER: &str = "0xb7bd9cef0e2826d783f2704d578efbaf705c2f3a";

fn fields(bytes: &[u8]) -> Vec<Field<'_>> {
    Reader::new(bytes).collect::<Result<_, _>>().unwrap()
}

#[test]
fn a_dwellir_call_goes_to_the_grpc_host_with_the_key_in_its_header() {
    let call = Call::l2_book(" k3y \n", &L2BookRequest::new("BTC"));
    assert_eq!((call.host(), call.port()), ("api-hyperliquid-mainnet-grpc.n.dwellir.com", 443));
    assert_eq!(call.path(), "/hyperliquid_l1_gateway.v3.MarketStreaming/StreamL2Book");
    assert_eq!(call.metadata(), [("x-api-key".to_owned(), "k3y".to_owned())]);
    assert_eq!(call.request(), [0x0a, 3, b'B', b'T', b'C']);
}

#[test]
fn debug_never_shows_the_key() {
    let call = Call::bbo("s3cret-key", &["BTC"]);
    let shown = format!("{call:?}");
    assert!(!shown.contains("s3cret"), "{shown}");
    assert!(shown.contains("x-api-key"), "{shown}");
}

#[test]
fn an_l2_book_request_writes_each_optional_field_that_is_set() {
    let precision = Precision::figures(5).unwrap().step(2).unwrap();
    let request = L2BookRequest::new("ETH").levels(0).precision(precision).strict(false);
    assert_eq!(
        fields(&request.encode()),
        [Field::Bytes(1, b"ETH"), Field::Varint(2, 0), Field::Varint(3, 5), Field::Varint(4, 2), Field::Varint(5, 0)]
    );
    assert_eq!(fields(&L2BookRequest::new("ETH").precision(Precision::FULL).encode()), [Field::Bytes(1, b"ETH")]);
}

#[test]
fn every_call_writes_its_request() {
    let user: Address = USER.parse().unwrap();
    let path = |call: &Call| call.path().rsplit('/').next().unwrap().to_owned();

    let bbo = Call::bbo("k", &["BTC", "ETH"]);
    assert_eq!(path(&bbo), "StreamBbo");
    assert_eq!(fields(bbo.request()), [Field::Bytes(1, b"BTC"), Field::Bytes(1, b"ETH")]);

    let trades = Call::trades("k", &["BTC"], &[user]);
    assert_eq!(path(&trades), "StreamTrades");
    assert_eq!(fields(trades.request()), [Field::Bytes(1, b"BTC"), Field::Bytes(2, USER.as_bytes())]);

    let fills = Call::user_fills("k", user, &["#14730"]);
    assert_eq!(path(&fills), "StreamUserFills");
    assert_eq!(fields(fills.request()), [Field::Bytes(1, USER.as_bytes()), Field::Bytes(2, b"#14730")]);

    let liquidations = Call::liquidation_fills("k", &[], &[]);
    assert_eq!(path(&liquidations), "StreamLiquidationFills");
    assert!(liquidations.request().is_empty(), "every coin and account");
    let narrowed = Call::liquidation_fills("k", &["BTC"], &[user]);
    assert_eq!(fields(narrowed.request()), [Field::Bytes(1, b"BTC"), Field::Bytes(2, USER.as_bytes())]);

    let l4 = Call::l4_book("k", "BTC", Some(false));
    assert_eq!(path(&l4), "StreamL4Book");
    assert_eq!(l4.request(), [0x0a, 3, b'B', b'T', b'C', 0x10, 0]);
    assert_eq!(Call::l4_book("k", "BTC", None).request(), [0x0a, 3, b'B', b'T', b'C']);
}
