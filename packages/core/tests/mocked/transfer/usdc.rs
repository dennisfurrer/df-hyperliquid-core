//! USDC between Core and HyperEVM, which goes through Circle's deposit wallet and not through the
//! contract's own `transfer` as every other token does.

use df_hyperliquid_core::transfer::evm_usdc::{CoreBalance, deposit_wallet, evm_usdc, usdc_to_core};
use df_hyperliquid_core::transfer::{UsdcRoute, usdc_routing};

use super::*;

/// Out: a send to USDC's system address. Home: the wallet is approved for exactly the amount on the ERC-20
/// and asked to deposit it to spot, two transactions with the account's next two nonces.
#[tokio::test]
async fn usdc_goes_to_hyperevm_and_comes_home_through_circle_s_deposit_wallet() {
    let venue = Venue::mainnet().info("usdcRouting", "transfer/usdc_routing_mainnet.json").exchange("default");
    let client = Client::new(venue, Network::Mainnet, clock, key());
    let me = key().address();
    let routing = usdc_routing(&client).await.unwrap();
    assert_eq!((routing.deposit_route, routing.withdrawal_route), (UsdcRoute::Cctp, UsdcRoute::Bridge));
    let ctx = Ctx { network: Network::Mainnet, account: me, keeping: Keeping::Apart, nonce: client.next_nonce() };
    let out = ctx.to_evm(&SpotToken::from(Network::Mainnet.usdc()), amount("25.5")).unwrap();
    client.send_user(&out.action).await.unwrap();

    let [sent] = client.http().actions().try_into().unwrap();
    assert_eq!(
        sent.action.compact(),
        format!(
            r#"{{"type":"spotSend","signatureChainId":"0xa4b1","hyperliquidChain":"Mainnet","destination":"0x2000000000000000000000000000000000000000","token":"USDC:0x6d1e7cde53ba9467b783cb7c530ce054","amount":"25.5","time":{}}}"#,
            ctx.nonce
        )
    );

    let (usdc, wallet) = (evm_usdc(Network::Mainnet), deposit_wallet(Network::Mainnet));
    let hyperevm = |nonce: &str| {
        let node = Venue::mainnet()
            .rpc_call(&usdc.to_hex(), &result(&format!("0x{}", "0".repeat(64))))
            .rpc("eth_getTransactionCount", &result(nonce))
            .rpc("eth_estimateGas", &node("eth_estimateGas"))
            .rpc("eth_gasPrice", &node("eth_gasPrice"))
            .rpc("eth_maxPriorityFeePerGas", &node("eth_maxPriorityFeePerGas"));
        Rpc::hyperevm(node, Network::Mainnet)
    };
    let (first, second) = (hyperevm("0x7"), hyperevm("0x8"));
    let ask = Call { to: Some(usdc), value: U256::ZERO, data: erc20::allowance(me, wallet) };
    let allowed = first.call(&CallRequest::of(None, &ask), BlockTag::Latest).await.unwrap();
    assert_eq!(erc20::read_amount(&allowed), Ok(U256::ZERO), "nothing approved yet");
    let [approve, deposit] = usdc_to_core(Network::Mainnet, dec("25.5"), CoreBalance::Spot).unwrap();
    let chain_id = Network::Mainnet.evm_chain_id();
    let raw = [send(&first, approve, chain_id).await, send(&second, deposit, chain_id).await];

    let word = |hex: &str| format!("{hex:0>64}");
    let owner_and_wallet = [&me.to_hex()[2..], &wallet.to_hex()[2..]].map(word).concat();
    assert_eq!(first.http().calls()[0]["params"][0]["data"], json!(format!("0xdd62ed3e{owner_and_wallet}")));
    let estimates = [(&first, 2), (&second, 1)].map(|(rpc, nth)| rpc.http().calls()[nth]["params"][0].clone());
    let approve_all = format!("0x095ea7b3{}{}", word(&wallet.to_hex()[2..]), word("1851960"));
    let deposit_all = format!("0x2b2dfd2c{}{}", word("1851960"), word("ffffffff"));
    assert_eq!(
        estimates,
        [
            json!({"from": me.to_hex(), "to": usdc.to_hex(), "data": approve_all}),
            json!({"from": me.to_hex(), "to": wallet.to_hex(), "data": deposit_all}),
        ]
    );
    assert_ne!(raw[0], raw[1]);
    assert!(usdc_to_core(Network::Mainnet, dec("0.0000001"), CoreBalance::Spot).is_err(), "finer than USDC goes");
}
