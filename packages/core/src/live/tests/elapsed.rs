//! The feed's time over clocks that step and stand still, each reading handed in.

use super::*;

/// The time goes on with the monotonic clock, whatever a correction does to the system's; an hour's
/// sleep counts, whichever clock stood still.
#[test]
fn a_feed_s_time_goes_on_through_corrections_and_counts_a_sleep() {
    let mut elapsed = Elapsed::new(1_000_000);
    for (monotonic, system, time, what) in [
        (500, 1_000_500, 500, "both run"),
        (900, 1_000_100, 900, "the system clock steps back 800 ms"),
        (1_900, 1_002_000, 1_900, "and is a little ahead"),
        (2_000, 4_602_100, 3_602_000, "an hour's sleep the monotonic clock missed"),
        (2_100, 1_002_200, 3_602_100, "the system clock steps back an hour"),
        (3_602_100, 4_602_200, 7_202_100, "an hour's sleep both clocks counted"),
    ] {
        assert_eq!(elapsed.at(monotonic, system), time, "{what}");
    }
    assert_eq!(elapsed.monotonic(7_202_350), 3_602_350, "250 ms from now on the monotonic clock");
}

/// Read a thousand times a second and more, the fractions lost to whole milliseconds add up to nothing.
#[test]
fn readings_less_than_a_millisecond_apart_do_not_run_the_time_ahead() {
    let mut elapsed = Elapsed::new(0);
    let last = (0..40_000u64).map(|quarter| elapsed.at(quarter / 4, quarter.div_ceil(4))).last();
    assert_eq!(last, Some(9_999));
}
