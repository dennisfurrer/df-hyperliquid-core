//! `/core` on testnet, with the `slh` feature: actions signed by a new ECDSA key that has no account,
//! with and without an SLH-DSA key, posted to `/core`. With no account nothing can execute; the
//! answer shows how far each request got:
//!
//! - `User or API Wallet <address> does not exist.` or `Must deposit before performing actions.
//!   User: <address>` with the key's own address: the node read the request and recovered the
//!   ECDSA signer from the same payload this crate signed.
//! - `SLH public key does not match the one set for the signer`: the node read the authentication,
//!   SLH-DSA signature included, and compared the key with the address's, which has none set.

use df_hyperliquid_core::account::{CoreSigner, SlhKey};
use df_hyperliquid_core::client::native::{Native, clock};
use df_hyperliquid_core::trade::Noop;
use df_hyperliquid_core::transfer::{Amount, SendAsset};
use df_hyperliquid_core::{Client, Network};

use super::new_key;

/// The venue's answer to one request, as text.
async fn answer(client: &Client<Native, CoreSigner>, what: &str, send: impl Future<Output = String>) -> String {
    let text = send.await;
    println!("{what} from {}: {text}", client.signer().address());
    text
}

#[tokio::test]
#[ignore = "posts to testnet: run by hand with `just testnet`"]
async fn core_reads_both_signatures() {
    let plain = Client::new(Native::new(), Network::Testnet, clock, CoreSigner::new(new_key(), None));
    let me = plain.signer().address().to_hex();
    let noop = answer(&plain, "noop, ECDSA only", async { format!("{:?}", plain.send_core(&Noop).await) }).await;
    assert!(noop.contains(&me), "the node recovered another address: {noop}");

    let slh = SlhKey::generate().unwrap();
    let both = Client::new(Native::new(), Network::Testnet, clock, CoreSigner::new(new_key(), Some(slh)));
    let me = both.signer().address().to_hex();
    let text = answer(&both, "noop, both keys", async { format!("{:?}", both.send_core(&Noop).await) }).await;
    assert!(text.contains("SLH public key does not match the one set for the signer"), "{me}: {text}");

    let new_slh = SlhKey::generate().unwrap();
    let me = plain.signer().address().to_hex();
    let text = answer(&plain, "setAuthState", async { format!("{:?}", plain.set_slh_key(&new_slh).await) }).await;
    assert!(text.contains(&me), "{text}");

    let to = "0x0000000000000000000000000000000000000002".parse().unwrap();
    let usdc = "USDC:0xeb62eee3685fc4c43992febcd9e75443";
    let send = SendAsset::new(to, "spot", "", usdc, Amount::parse("1").unwrap(), plain.next_nonce());
    let text = answer(&plain, "sendAsset", async { format!("{:?}", plain.send_core_user(&send).await) }).await;
    assert!(text.contains(&me), "{text}");
}
