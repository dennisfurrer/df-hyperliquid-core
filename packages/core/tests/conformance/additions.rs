//! The actions added since 1.0.0, against `vectors/nktkas-0.33.3-additions.json`: each built through
//! this crate's constructors, then its posted JSON, hash or digest, and signature compared with the
//! SDK's on both networks. The file says which cases are the SDK's own and which are the docs' shape
//! signed by it; the venue's Python SDK 0.24.0 makes the same signatures.

use df_hyperliquid_core::account::{
    EvmUserModify, LocalKey, RegisterReferrer, SetDisplayName, SpotUser, SubAccountModify, UserPortfolioMargin,
};
use df_hyperliquid_core::client::Network;
use df_hyperliquid_core::client::gossip::GossipPriorityBid;
use df_hyperliquid_core::deploy::PerpDeploy;
use df_hyperliquid_core::deploy::perp::PremiumFormula;
use df_hyperliquid_core::earn::staking::{LinkStakingUser, StakingLinkDisableTradingUser};
use df_hyperliquid_core::earn::vaults::{CreateVault, VaultDistribute, VaultModify};
use df_hyperliquid_core::earn::votes::ValidatorL1Vote;
use df_hyperliquid_core::trade::{
    Asset, Builder, BuilderFee, Cancel, CancelByCloid, Cloid, Order, PlaceOrder, PriorityRate, Side, SubBuilder, Tif,
    TopUpIsolatedOnlyMargin, Twap, TwapStart,
};
use df_hyperliquid_core::transfer::{AgentSendAsset, Amount, PERP_DEX, SPOT_DEX, UsdClassTransfer};
use df_hyperliquid_core::utils::sign::{L1Action, UserAction, digest_of_wallet_json};
use df_hyperliquid_core::utils::{Address, Dec, Json, hex};

const ADDITIONS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/nktkas-0.33.3-additions.json"));

const USER: &str = "0x0d1d9635d0640821d15e323ac8adadfa9c111414";
const OTHER: &str = "0x3c44cdddb6a900fa2b585dd299e03d12fa4293bc";
const VAULT: &str = "0xdfc24b077bc1425ad1dea75bcb6f8158e10df303";

fn dec(text: &str) -> Dec {
    text.parse().unwrap()
}

fn address(text: &str) -> Address {
    text.parse().unwrap()
}

fn amount(typed: &str) -> Amount {
    Amount::parse(typed).unwrap()
}

fn text<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key).and_then(Json::as_str).unwrap_or_else(|| panic!("no {key}"))
}

fn network(case: &Json) -> Network {
    match case.get("isTestnet").and_then(Json::as_bool) {
        Some(true) => Network::Testnet,
        Some(false) => Network::Mainnet,
        None => panic!("no isTestnet"),
    }
}

/// The file's key, nonce and the cases under `list`.
fn cases(list: &str) -> (LocalKey, u64, Vec<Json>) {
    let file = Json::parse(ADDITIONS).unwrap();
    let key = LocalKey::from_hex(text(&file, "key")).unwrap();
    let nonce = file.get("nonce").and_then(Json::as_u64).unwrap();
    (key, nonce, file.get(list).and_then(Json::as_array).unwrap().to_vec())
}

fn signature_of(case: &Json) -> (String, String, u64) {
    let expected = case.get("signature").unwrap();
    (text(expected, "r").to_owned(), text(expected, "s").to_owned(), expected.get("v").and_then(Json::as_u64).unwrap())
}

fn bid(asset: u32, tif: Tif) -> Order {
    Order::limit(Asset::from_id(asset), Side::Buy, dec("80000"), dec("0.001"), tif)
}

fn twap() -> Twap {
    Twap::new(Asset::from_id(0), Side::Buy, dec("0.01"), 30).unwrap()
}

fn builder() -> Builder {
    Builder::new(address(OTHER), BuilderFee::from_tenths(10))
}

/// Each L1 case from typed inputs, the ones the vectors were made with.
fn l1(name: &str, nonce: u64) -> Box<dyn L1Action> {
    let rate = |units: u32| PriorityRate::from_units(units).unwrap();
    let gossip = |slot: u8, ip: &str, most: &str| GossipPriorityBid::new(slot, ip.parse().unwrap(), dec(most)).unwrap();
    match name {
        "order.priorityAlo" => {
            Box::new(PlaceOrder::new(vec![bid(0, Tif::Alo), bid(110_001, Tif::Alo)]).prioritized(rate(1)).unwrap())
        }
        "order.priorityIoc" => Box::new(
            PlaceOrder::one(bid(0, Tif::Ioc)).prioritized(PriorityRate::FASTEST_IOC).unwrap().through(builder()),
        ),
        "order.subBuilders" => {
            let shares = [SubBuilder::new(address(USER), 50_000), SubBuilder::new(address(VAULT), 1)];
            Box::new(PlaceOrder::one(bid(0, Tif::Gtc)).through(builder().sharing(&shares).unwrap()))
        }
        "cancel.fast" => Box::new(Cancel::one(Asset::from_id(0), 91_490_942).fast()),
        "cancelByCloid.fast" => Box::new(CancelByCloid::one(Asset::from_id(0), Cloid::from_u128(1)).fast()),
        "twapOrder.startAbove" => Box::new(twap().starting(TwapStart::Above(dec("90000"))).unwrap()),
        "twapOrder.startBelowWorst" => Box::new(
            twap()
                .starting(TwapStart::Below(dec("80000.5")))
                .and_then(|twap| twap.no_worse_than(dec("95000")))
                .unwrap(),
        ),
        "twapOrder.worst" => Box::new(twap().no_worse_than(dec("95000")).unwrap()),
        "topUpIsolatedOnlyMargin" => {
            Box::new(TopUpIsolatedOnlyMargin::new(Asset::from_id(110_001), dec("2.5")).unwrap())
        }
        "subAccountModify" => Box::new(SubAccountModify::rename(address(USER), "desk two").unwrap()),
        "setDisplayName" => Box::new(SetDisplayName::new("dfu").unwrap()),
        "setDisplayName.removed" => Box::new(SetDisplayName::removed()),
        "registerReferrer" => Box::new(RegisterReferrer::new("DFU").unwrap()),
        "spotUser.keepDust" => Box::new(SpotUser::keep_dust()),
        "spotUser.sellDust" => Box::new(SpotUser::sell_dust()),
        "evmUserModify.big" => Box::new(EvmUserModify::big_blocks()),
        "evmUserModify.small" => Box::new(EvmUserModify::small_blocks()),
        "gossipPriorityBid" => Box::new(gossip(0, "203.0.113.7", "1")),
        "gossipPriorityBid.slot2" => Box::new(gossip(2, "203.0.113.7", "10.3622681")),
        "createVault" => {
            Box::new(CreateVault::new("Test vault", "A vault that tests things.", dec("100.5"), nonce).unwrap())
        }
        "vaultModify" => {
            Box::new(VaultModify::new(address(VAULT)).allow_deposits(false).always_close_on_withdraw(true))
        }
        "vaultModify.one" => Box::new(VaultModify::new(address(VAULT)).always_close_on_withdraw(false)),
        "vaultDistribute" => Box::new(VaultDistribute::new(address(VAULT), dec("12.5")).unwrap()),
        "vaultDistribute.close" => Box::new(VaultDistribute::close(address(VAULT))),
        "validatorL1Vote" => Box::new(ValidatorL1Vote::delist("ATOM")),
        "setFeeTrialsDisabled" => {
            Box::new(PerpDeploy::SetFeeTrialsDisabled { dex: "xyz".parse().unwrap(), disabled: true })
        }
        "setFundingPremiumFormulas" => Box::new(
            PerpDeploy::set_funding_premium_formulas([
                ("xyz:ETH", PremiumFormula::ImpactMid),
                ("xyz:BTC", PremiumFormula::ImpactSpread),
            ])
            .unwrap(),
        ),
        "setExternalPerpPxBounds" => Box::new(
            PerpDeploy::set_external_perp_px_bounds([("xyz:ETH", None), ("xyz:BTC", Some(dec("0.05")))]).unwrap(),
        ),
        "agentSendAsset.toSubAccount" => Box::new(
            AgentSendAsset::new(address(OTHER), SPOT_DEX, SPOT_DEX, Network::Mainnet.usdc().wire, amount("2"), nonce)
                .to(address(USER)),
        ),
        "agentSendAsset.fromSubAccount" => Box::new(
            AgentSendAsset::new(address(OTHER), SPOT_DEX, PERP_DEX, Network::Mainnet.usdc().wire, amount("1.5"), nonce)
                .from_sub_account(address(USER)),
        ),
        other => panic!("no such case {other}"),
    }
}

fn user_signed(name: &str, nonce: u64) -> Box<dyn UserAction> {
    match name {
        "usdClassTransfer.forSubAccount" => {
            Box::new(UsdClassTransfer::new(amount("12.50"), true, nonce).for_sub_account(address(USER)))
        }
        "linkStakingUser.request" => Box::new(LinkStakingUser::request(address(USER), nonce)),
        "linkStakingUser.finalize" => Box::new(LinkStakingUser::finalize(address(OTHER), nonce)),
        "stakingLinkDisableTradingUser" => Box::new(StakingLinkDisableTradingUser::new(address(OTHER), nonce)),
        "userPortfolioMargin" => Box::new(UserPortfolioMargin::new(address(USER), true, nonce)),
        other => panic!("no such case {other}"),
    }
}

#[test]
fn every_l1_action_added_hashes_and_signs_as_the_sdk_does() {
    let (key, nonce, cases) = cases("l1");
    assert_eq!(cases.len(), 60, "30 actions, each on both networks");
    for case in &cases {
        let (name, network) = (text(case, "name"), network(case));
        let action = l1(name, nonce);
        assert_eq!(action.wire(), case.get("action").unwrap().compact(), "{name}: the posted action");
        assert_eq!(hex::encode_prefixed(&action.connection_id(nonce, None)), text(case, "actionHash"), "{name}: hash");
        let signature = key.sign_digest(&action.digest(nonce, None, network)).unwrap();
        let made = (signature.r_hex(), signature.s_hex(), u64::from(signature.v()));
        assert_eq!(made, signature_of(case), "{name} on {network}: the signature");
    }
}

#[test]
fn every_user_signed_action_added_signs_as_the_sdk_does() {
    let (key, nonce, cases) = cases("userSigned");
    assert_eq!(cases.len(), 10, "five actions, each on both networks");
    for case in &cases {
        let (name, network) = (text(case, "name"), network(case));
        let action = user_signed(name, nonce);
        assert_eq!(action.wire(network), case.get("action").unwrap().compact(), "{name} on {network}: the action");
        let digest = action.digest(network);
        assert_eq!(digest_of_wallet_json(&action.wallet_json(network)), Ok(digest), "{name} on {network}");
        let signature = key.sign_digest(&digest).unwrap();
        let made = (signature.r_hex(), signature.s_hex(), u64::from(signature.v()));
        assert_eq!(made, signature_of(case), "{name} on {network}: the signature");
    }
}
