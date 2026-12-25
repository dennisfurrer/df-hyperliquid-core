//! A staking account linked to a trading one through two [`Client`]s, one a key each; what a validator's
//! operator votes on; and the interest a lender is paid.

use df_hyperliquid_core::earn::lending::user_interest;
use df_hyperliquid_core::earn::staking::LinkStakingUser;
use df_hyperliquid_core::earn::votes::{Proposal, ValidatorL1Vote, validator_l1_votes};

use super::*;

/// An HLP strategy that lends its USDC, as recorded.
const SUPPLIER: &str = "0x469f690213c467c39a23efacfd2816896009d7d8";

/// The trading account asks, naming the staking account; the staking account finalizes, naming the trading
/// account. Each is signed by its own account's key for mainnet's chain.
#[tokio::test]
async fn the_trading_account_asks_for_a_link_and_the_staking_account_finalizes_it() {
    let trader = key();
    let staker = df_hyperliquid_core::account::LocalKey::from_hex(&format!("0x{}", "07".repeat(32))).unwrap();
    let (trading, staking) = (trader.address(), staker.address());
    let client = |key| Client::new(Venue::mainnet().exchange("default"), Network::Mainnet, clock, key);
    let (asks, finalizes) = (client(trader), client(staker));

    asks.send_user(&LinkStakingUser::request(staking, asks.next_nonce())).await.unwrap();
    finalizes.send_user(&LinkStakingUser::finalize(trading, finalizes.next_nonce())).await.unwrap();

    for (client, user, is_finalize) in [(&asks, staking, false), (&finalizes, trading, true)] {
        let [sent] = client.http().actions().try_into().unwrap();
        assert_eq!(
            sent.action.compact(),
            format!(
                r#"{{"type":"linkStakingUser","signatureChainId":"0xa4b1","hyperliquidChain":"Mainnet","user":"{}","isFinalize":{is_finalize},"nonce":{}}}"#,
                user.to_hex(),
                sent.nonce
            )
        );
        assert_eq!(sent.chain.as_deref(), Some("Mainnet"));
    }
}

/// A validator joins a vote to delist a coin that is still open. A lender's hourly interest is read from a
/// start on.
#[tokio::test]
async fn a_validator_joins_an_open_vote_and_a_lender_reads_what_it_was_paid() {
    let venue = Venue::mainnet()
        .info("validatorL1Votes", "stake/votes_mainnet.json")
        .info("userBorrowLendInterest", "lend/interest_mainnet.json")
        .exchange("default")
        .signed_by(key().address());
    let client = Client::new(venue, Network::Mainnet, clock, key());

    let votes = validator_l1_votes(&client).await.unwrap();
    let Proposal::Delist(coin) = &votes[0].action else { panic!("{votes:?}") };
    client.send(&ValidatorL1Vote::delist(coin)).await.unwrap();
    let paid = user_interest(&client, address(SUPPLIER), 1_797_900_000_000, None).await.unwrap();
    assert_eq!(Dec::checked_sum(paid.iter().map(|hour| hour.supply)), Some(dec("850.95275584")));

    let [sent] = client.http().actions().try_into().unwrap();
    assert_eq!(sent.action.compact(), r#"{"type":"validatorL1Vote","D":"APEX"}"#);
    assert_eq!(
        compact(&client.http().reads())[1],
        format!(r#"{{"type":"userBorrowLendInterest","user":"{SUPPLIER}","startTime":1797900000000}}"#)
    );
}
