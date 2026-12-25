//! A vault led through the [`Client`]: opened, kept to the leader's rules, paid out and closed.

use df_hyperliquid_core::earn::vaults::{CreateVault, VaultDistribute, VaultModify, created, vault_summaries};

use super::*;

const VAULT: &str = "0xdfc24b077bc1425ad1dea75bcb6f8158e10df303";

/// One new vault, in the shape `@nktkas/hyperliquid` 0.33.3 gives the read: both networks answered an
/// empty list on 2026-12-24.
const NEWEST: &str = r#"[{"name":"Test vault","vaultAddress":"0xdfc24b077bc1425ad1dea75bcb6f8158e10df303","leader":"0x14791697260e4c9a71f18484c9f997b308e59325","tvl":"100.5","isClosed":false,"relationship":{"type":"normal"},"createTimeMillis":1790412105001}]"#;

/// The answer to `createVault` names the vault, which the next actions are about. The action carries its
/// own nonce and is signed at it.
#[tokio::test]
async fn a_leader_opens_a_vault_stops_deposits_pays_out_and_closes_it() {
    let venue = Venue::mainnet()
        .info_text("vaultSummaries", NEWEST)
        .exchange_text(&format!(r#"{{"status":"ok","response":{{"type":"createVault","data":"{VAULT}"}}}}"#))
        .exchange("default")
        .exchange("default")
        .exchange("default")
        .signed_by(key().address());
    let client = Client::new(venue, Network::Mainnet, clock, key());

    let nonce = client.next_nonce();
    let open = CreateVault::new("Test vault", "A vault that tests things.", dec("100.5"), nonce).unwrap();
    let vault = created(&client.send_at(&open, open.nonce()).await.unwrap()).unwrap();
    let newest = vault_summaries(&client).await.unwrap();
    assert_eq!((newest[0].vault_address, newest[0].tvl), (vault, dec("100.5")));
    client.send(&VaultModify::new(vault).allow_deposits(false)).await.unwrap();
    client.send(&VaultDistribute::new(vault, dec("12.5")).unwrap()).await.unwrap();
    client.send(&VaultDistribute::close(vault)).await.unwrap();

    let actions = client.http().actions();
    let wires: Vec<String> = actions.iter().map(|sent| sent.action.compact()).collect();
    assert_eq!(
        wires,
        [
            format!(
                r#"{{"type":"createVault","name":"Test vault","description":"A vault that tests things.","initialUsd":100500000,"nonce":{nonce}}}"#
            ),
            format!(
                r#"{{"type":"vaultModify","vaultAddress":"{VAULT}","allowDeposits":false,"alwaysCloseOnWithdraw":null}}"#
            ),
            format!(r#"{{"type":"vaultDistribute","vaultAddress":"{VAULT}","usd":12500000}}"#),
            format!(r#"{{"type":"vaultDistribute","vaultAddress":"{VAULT}","usd":0}}"#),
        ]
    );
    assert_eq!(actions[0].nonce, nonce, "signed at the nonce it carries");
}
