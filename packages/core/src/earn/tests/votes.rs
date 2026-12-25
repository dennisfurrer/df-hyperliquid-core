//! Open validator votes as mainnet answered them, 2026-12-24.

use super::*;

const VOTES: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/stake/votes_mainnet.json"));

/// A vote to delist a coin, and one of another kind kept as written, so a new kind does not keep the
/// others from reading.
#[test]
fn a_vote_reads_with_what_it_would_do_and_who_voted() {
    let votes: Vec<OpenVote> = serde_json::from_str(VOTES).unwrap();
    let apex = &votes[0];
    assert_eq!((apex.action.clone(), apex.expire_time), (Proposal::Delist("APEX".to_owned()), 1_798_536_604_776));
    assert!(apex.votes.len() > 10, "{}", apex.votes.len());
    let other: OpenVote = serde_json::from_str(r#"{"expireTime":1,"action":{"O":{"name":"x"}},"votes":[]}"#).unwrap();
    assert_eq!(
        (other.action, other.quorum_reached),
        (Proposal::Other(Json::parse(r#"{"O":{"name":"x"}}"#).unwrap()), false)
    );
}
