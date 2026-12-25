//! The venue's clock against a program's own, over mainnet's answer of 2026-12-24.

use super::*;

const STATUS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/client/exchange_status_mainnet.json"));

/// Asked at `asked` and answered at `answered` by the program's clock: the venue read its own about halfway.
#[test]
fn the_venue_s_clock_is_measured_from_the_middle_of_the_read() {
    let status: ExchangeStatus = serde_json::from_str(STATUS).unwrap();
    assert_eq!((status.time, status.special_statuses.as_ref()), (1_798_150_388_614, None));
    let at = |early: u64, late: u64| status.ahead_ms(status.time - early, status.time + late);
    assert_eq!((at(200, 200), at(300, 100), at(100, 300)), (0, 100, -100));
    assert_eq!(status.ahead_ms(0, 0), 1_798_150_388_614);
    let odd: ExchangeStatus = serde_json::from_str(r#"{"time":1,"specialStatuses":["halted"]}"#).unwrap();
    assert!(odd.special_statuses.is_some(), "kept as written, whatever it is");
}
