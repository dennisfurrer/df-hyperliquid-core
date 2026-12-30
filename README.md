<p align="center">
  <a href="https://dfurrer.com">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://dfu-cl-storybook.pages.dev/brand/markdfu-raised.svg">
      <img src="https://dfu-cl-storybook.pages.dev/brand/markdfu-raised-ink.svg" alt="DFU" width="72">
    </picture>
  </a>
</p>

# df-hyperliquid-core

[![crates.io](https://img.shields.io/crates/v/df-hyperliquid-core.svg)](https://crates.io/crates/df-hyperliquid-core)
[![docs.rs](https://img.shields.io/docsrs/df-hyperliquid-core)](https://docs.rs/df-hyperliquid-core)
[![license](https://img.shields.io/crates/l/df-hyperliquid-core.svg)](#license)
[![check](https://github.com/dennisfurrer/df-hyperliquid-core/actions/workflows/check.yml/badge.svg)](https://github.com/dennisfurrer/df-hyperliquid-core/actions/workflows/check.yml)

Rust SDK for [Hyperliquid](https://hyperliquid.xyz): markets, trading, transfers, earn, validators and deploys (spot, HIP-3 and HIP-4) in one crate, with full parity with the Hyperliquid API docs, exact decimals, the fastest websocket parsing of the SDKs benchmarked, the fastest signing of them with the optional `secp256k1` feature (on the same C library go-hyperliquid uses), a pure-Rust default that signs faster than the other Rust SDKs benchmarked, native or wasm transports, and Dwellir's gRPC market streams on native targets and Cloudflare Workers.

Project page: [dfurrer.com/products/df-hyperliquid-core](https://dfurrer.com/products/df-hyperliquid-core). For how Hyperliquid itself works (HyperCore, the HyperEVM, perps, outcome markets, signing, rate limits), see [HyperBooks](https://hyperbooks.xyz), the Hyperliquid documentation by the same author, and its [list of Hyperliquid SDKs and developer tools](https://hyperbooks.xyz/start/developer-tools/).

## SDK

```text
df-hyperliquid-core
├── client          the Client, networks, rate limits, the venue's clock
│   ├── http        /info and /exchange, the wire, the limit gate
│   ├── explorer    blocks and transactions, with why one was refused
│   ├── gossip      the auctions for a node's place in the gossip queue
│   ├── evm         HyperEVM JSON-RPC, transactions, ABI, precompiles, CoreWriter
│   ├── native      reqwest and tokio-tungstenite (feature native), gRPC over rustls (with grpc)
│   ├── web         fetch and WebSocket (feature web)
│   └── workers     gRPC over a Cloudflare Worker's socket (feature workers)
├── markets         what is listed and what it trades at
│   ├── perps       meta, funding, margin tables
│   ├── spot        meta, token details
│   ├── dexes       HIP-3 dexes and their limits
│   └── outcomes    HIP-4 meta, books, prices, templates
├── account         what an address holds and who may sign for it
│   ├── holdings    perps, spot, outcomes, worth, what an order may use
│   ├── history     fills, orders, ledger, portfolio, fees
│   ├── keys        signers, API wallets, multi-sig, builder approvals, SLH-DSA keys
│   └── settings    margin mode, subaccounts, referrals, display name, rate limits
├── trade           orders on every market
│   ├── orders      market, limit, trigger, TP/SL, scale, TWAP, close
│   ├── manage      cancel, modify, dead man's switch
│   ├── margin      leverage, isolated margin, margin tables
│   ├── builder     builder fees, their caps and how they are shared
│   └── outcomes    outcome fees, split and merge
├── transfer        sends, withdrawals, Arbitrum deposits, HyperCore to HyperEVM and back
├── earn            staking, vaults, lending, validators and their votes
├── deploy          spot tokens, deploy auctions, HIP-3 dexes, HIP-4 outcome markets
├── live            websocket subscriptions, frames, connection state, a kept store
├── grpc            gRPC streams: protobuf, HTTP/2, Dwellir's calls and messages (feature grpc)
├── dwellir         Dwellir's endpoints: gRPC, the order book websocket, /info
└── utils           decimals, rounding, asset ids, units, time, hex, nonces, signing
```

```mermaid
graph TB
    app["<b>your app</b>"]

    subgraph sdk ["df-hyperliquid-core"]
        domains["<b>markets, account, trade</b><br/><b>transfer, earn, deploy</b><br/>reads and actions"]
        live["<b>live</b><br/>subscriptions, store"]
        client["<b>client</b><br/>sign, send, rate limits"]
        utils["<b>utils</b><br/>decimals, rounding, ids"]
    end

    subgraph hl ["Hyperliquid"]
        rest["<b>/info</b><br/><b>/exchange</b>"]
        ws["<b>websocket</b>"]
        evm["<b>HyperEVM</b>"]
    end

    app --> domains
    app --> live
    domains --> client
    live --> client
    domains --> utils
    client --> rest
    client --> ws
    client --> evm
```

## Cargo features

| Feature | Default | What it adds |
|---|---|---|
| `sign` | yes | Signing and recovery through k256, pure Rust. Without it, actions build and hash but nothing signs. |
| `native` | yes | HTTP and websocket for native programs: reqwest and tokio-tungstenite. |
| `web` | no | HTTP and websocket for the browser and Workers: fetch and WebSocket. |
| `grpc` | no | gRPC server-streaming calls with typed messages, for Dwellir's market streams. The protocol has no I/O and no dependencies; with `native` it adds a TLS stream over tokio and rustls. |
| `workers` | no | gRPC in Cloudflare Workers, over a socket from `connect()` in `cloudflare:sockets`. Implies `web` and `grpc`; wasm32 only, and only a Worker can load the module. |
| `secp256k1` | no | On native targets, signing and recovery through libsecp256k1, the C library Bitcoin Core uses: about 1.4 times as fast to sign and twice as fast to recover, with the same bytes. Needs a C compiler for the target, which matters for musl and cross builds. No effect on wasm. |
| `slh` | no | Beta, testnet only. Actions sent to the venue's `/core`, signed by the account's ECDSA key and, once the address has set one, an SLH-DSA-SHA2-128s key, a signature scheme meant to hold against quantum computers. Pure Rust (RustCrypto's `slh-dsa`), on native and wasm. An SLH-DSA signature takes about 70 ms and is 7,856 bytes. The venue's spec for `/core` is still changing, so this may change in a minor release. |
| `offline` | no | The transports refuse anything signed, over HTTP and the websocket, for a dependent's test build. |

## Examples

| Example | What it does |
|---|---|
| `cargo run -p df-hyperliquid-core --release --example quickstart` | Reads what is listed, every mid, BTC's book and last hour of candles, and with `HL_ADDRESS` an account's value, positions, spot balances and open orders; no key |
| `cargo run -p df-hyperliquid-core --release --example market_order` | Reads BTC's meta, book and context from mainnet, prints the unsigned market order for a $20 long |
| `HL_PRIVATE_KEY=0x... cargo run -p df-hyperliquid-core --release --example signed_order` | Signs a post-only BTC limit buy 30% under the mid and the cancel for it, and prints both signed bodies; with `HL_SEND=1` it places the order on mainnet and cancels it |
| `cargo run -p df-hyperliquid-core --release --example subscribe` | Opens the mainnet websocket, subscribes to BTC's book and trades, prints ten updates and exits |
| `HL_PRIVATE_KEY=0x... cargo run -p df-hyperliquid-core --release --example outcome_trade` | Lists the HIP-4 outcome markets with their titles, picks one with a bid, signs a post-only buy of Yes at half the bid and the cancel for it; with `HL_SEND=1` it places the order and cancels it |
| `cargo build -p df-hyperliquid-core --example web_book --no-default-features --features sign,web --target wasm32-unknown-unknown` | Builds a wasm module that exports `btcMid()`, which reads BTC's book through the global `fetch`; bind it with `wasm-bindgen --target nodejs` or `--target web` |
| `DWELLIR_API_KEY=... cargo run -p df-hyperliquid-core --release --features grpc --example dwellir_book -- 10` | Streams BTC's book from Dwellir over gRPC for 10 seconds and prints books a second, levels a side and blocks skipped; the key is never printed |
| `cargo run -p df-hyperliquid-core --release --example market_maker` | A quoting loop on BTC: two post-only quotes from the live touch, requoted as one `batchModify` over the websocket, with a position and loss limit, the dead man's switch, cancel on exit and a watchdog. By default it reads mainnet and signs every requote for testnet without sending, and prints the time each stage takes; `HL_SEND=1` trades on testnet |

Each example, its environment variables and the market maker's design are in [examples/README.md](packages/core/examples/README.md).

## Dwellir

[Dwellir](https://www.dwellir.com) runs Hyperliquid mainnet nodes and serves their data three ways, each with an API key. The `dwellir` module has the endpoints; the key goes only where Dwellir reads it.

| Endpoint | What it serves | In this crate |
|---|---|---|
| gRPC, `api-hyperliquid-mainnet-grpc.n.dwellir.com:443`, key in the `x-api-key` header | `MarketStreaming`: the venue's websocket channels as gRPC streams | `grpc::Call`, read with `grpc::market`; streamed by `client::native::grpc::Stream` or `client::workers::Stream` |
| Order book websocket, `dwellir::book_ws_url(key)` | The venue's websocket protocol; a full 20-level `l2Book` on every block, about 14 a second for BTC; no answer to `ping` | `Feed::start_at(dwellir::book_ws_url(&key), session)` |
| Info, `dwellir::info_url(key)` | The venue's `/info` protocol | `Client::with_info_url(dwellir::info_url(&key))`: reads go to Dwellir, actions still go to the venue's `/exchange` |

Measured for BTC on 2026-12-01: `StreamL2Book` sent 14.1 books a second with 20 levels a side, about 100 ms earlier at the median than the same book on Dwellir's websocket; `StreamBbo` sent about 8 frames a second.

gRPC calls in the crate, each read into the crate's own types:

| Call | Request | Each message reads as |
|---|---|---|
| `StreamL2Book` | `Call::l2_book(key, &L2BookRequest::new(coin))`, with levels, `nSigFigs`, `mantissa` and `strict` | `L2BookUpdate`: a `markets::Book` and the block number |
| `StreamBbo` | `Call::bbo(key, &coins)`, 1 to 20 coins | `BboUpdate`: a `live::Bbo` and the block number |
| `StreamTrades` | `Call::trades(key, &coins, &users)` | `TradesUpdate`: one block's `markets::Trade`s with every address on each side |
| `StreamUserFills` | `Call::user_fills(key, user, &coins)` | `FillsUpdate`: one block's `account::history::Fill`s with each fill's account, builder and a sequence number |
| `StreamLiquidationFills` | `Call::liquidation_fills(key, &coins, &users)` | `FillsUpdate` |
| `StreamL4Book` | `Call::l4_book(key, coin, mirror)` | `L4BookUpdate`: a snapshot of every resting order with its owner, then each block's changes as the node's JSON |

```toml
df-hyperliquid-core = { version = "1.2.0-beta", features = ["grpc"] }
```

```rust
use df_hyperliquid_core::client::native::grpc::Stream;
use df_hyperliquid_core::grpc::{Call, L2BookRequest, L2BookUpdate};

let key = std::env::var("DWELLIR_API_KEY")?;
let mut stream = Stream::open(&Call::l2_book(&key, &L2BookRequest::new("BTC"))).await?;
while let Some(update) = stream.next_as::<L2BookUpdate>().await? {
    println!("block {}: {:?}", update.block_number, update.book.touch());
}
```

The gRPC client is written for this crate: HTTP/2, HPACK and gRPC framing with no I/O and no clock (`grpc::Conn`), so the same code runs natively and in a Cloudflare Worker, where reading the system clock panics. Dwellir's server takes HTTP/2 without ALPN, which a Worker's socket cannot offer. A call does not reconnect: when it ends with `ABORTED`, `UNAVAILABLE` or a closed connection (`GrpcError::resubscribe` is true), or ends cleanly, make it again. `StreamL2Book` and `StreamBbo` open with the current state, so nothing is lost; trades and fills are live only, and a gap in `FillsUpdate::sequence` shows a loss. The server sends no heartbeats, so a quiet stream is not a dead one.

## Feature parity

Full parity with the [Hyperliquid API docs](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api): every info request, exchange action, websocket channel and HyperEVM method the docs list for mainnet is in the crate, but for what is under [Not included](#not-included). So are the reads and actions the venue takes and the docs leave out, where another SDK or the venue's own interface shows their shape; each says so in its doc comment.

How the signed actions are checked:

- Against @nktkas/hyperliquid and the official Python SDK, byte for byte, in `tests/conformance`.
- On testnet, with `just testnet`: every L1 action and every user-signed action is signed by a new key that has no account and posted to `/exchange`, alone and again inside a multi-sig. The node must read the action and recover that key's address, which shows it parsed every field and hashed the same bytes. Nothing can execute from an empty account. All 189 L1 actions the node accepts and all 25 user-signed ones pass both ways, with either signing backend (2026-12-24).
- The units of the numbers that cannot be undone (genesis amounts, gas, validator commission and stake, open interest caps) are confirmed against real mainnet and testnet deploys and the state they produced, and each one is named in its doc comment.

| API area | Status | Module |
|---|---|---|
| Info: perps (meta, contexts, all dexes' metas, funding, predicted funding, open interest caps, largest market orders, active asset data, dex limits and status, categories, annotations, deploy auction) | Supported | `markets::perps`, `markets::dexes`, `account::holdings`, `deploy` |
| Info: spot (meta, contexts, balances, token details, deploy state, pair deploy auction) | Supported | `markets::spot`, `account::holdings`, `deploy` |
| Info: HIP-4 outcomes (meta, templates, settled outcomes, deployer limits) | Supported | `markets::outcomes` |
| Info: market data (mids, L2 book, candles, recent trades) | Supported | `markets` |
| Info: user state (clearinghouse, open orders, order status, rate limit, role, subaccounts on every dex, fees, referral, abstraction, agents, multi-sig signers, builder fee approval, approved builders, legal check) | Supported | `account` |
| Info: history (fills, fills by time, historical orders, TWAP history, slice fills and slice fills by time, funding, ledger, portfolio) | Supported | `account::history`, `markets::perps` |
| Info: vaults, staking and lending (vault details and equities, new vaults, delegations, staking summary, history and rewards, validators and their open votes, borrow and lend states, interest paid) | Supported | `earn` |
| Info: the venue's clock, USDC routes, gossip priority auctions and root peers | Supported | `client`, `transfer` |
| Explorer: block, transaction, an address's latest | Supported | `client::explorer` |
| Exchange: orders (limit, market, trigger, TP/SL, trailing stop, scale, close), with a priority fee | Supported | `trade::orders` |
| Exchange: cancel, cancel by cloid, fast cancels, schedule cancel, noop | Supported | `trade::manage` |
| Exchange: modify, batch modify | Supported | `trade::manage` |
| Exchange: TWAP order, with a start price and a worst price, and cancel | Supported | `trade::orders` |
| Exchange: leverage, isolated margin and `topUpIsolatedOnlyMargin` | Supported | `trade::margin` |
| Exchange: transfers (`usdSend`, `spotSend`, `sendAsset`, `agentSendAsset`, `usdClassTransfer`, subaccount transfers, `sendToEvmWithData`, HyperCore to HyperEVM and back, USDC through Circle's deposit wallet) | Supported | `transfer`, `account::settings` |
| Exchange: withdrawals (`withdraw3`) and Arbitrum deposits | Supported | `transfer` |
| Exchange: vaults (`vaultTransfer`, `hip3LiquidatorTransfer`, `createVault`, `vaultModify`, `vaultDistribute`) | Supported | `earn::vaults` |
| Exchange: staking (`cDeposit`, `cDeposit2`, `cWithdraw`, `tokenDelegate`, `claimRewards`, `linkStakingUser`, `stakingLinkDisableTradingUser`) | Supported | `earn::staking`, `account::settings` |
| Exchange: lending (`borrowLend`) | Supported | `earn::lending` |
| Exchange: API wallets (`approveAgent`) | Supported | `account::keys` |
| Exchange: builder fees (`approveBuilderFee`), shared among several builders | Supported | `account::keys`, `trade::builder` |
| Exchange: account settings (`userSetAbstraction`, `agentSetAbstraction`, `userPortfolioMargin`, `createSubAccount`, `subAccountModify`, `setReferrer`, `registerReferrer`, `setDisplayName`, `spotUser`, `evmUserModify`, `reserveRequestWeight`) | Supported | `account::settings` |
| Exchange: HIP-4 outcome positions (`userOutcome`: split, merge, `mergeQuestion`, `negateOutcome`) | Supported | `trade::outcomes` |
| Exchange: multi-sig (`multiSig` around L1 and user-signed actions, `convertToMultiSigUser`) | Supported | `utils::sign::multi_sig`, `account::keys` |
| Exchange: validator actions (`validatorL1Stream`, `validatorL1Vote`, `authorizeAqav2Role`, `CValidatorAction`, `CSignerAction`, `gossipPriorityBid`) | Supported | `deploy::aligned`, `earn::validator`, `earn::votes`, `client::gossip` |
| Deploy: spot tokens (`spotDeploy`, every sub-action the node accepts, and `finalizeEvmContract`) | Supported | `deploy::spot` |
| Deploy: HIP-3 perp dexes (`perpDeploy`, every sub-action) | Supported | `deploy::perp` |
| Deploy: HIP-4 outcome markets (`outcomeDeploy`, `activateOutcomeDeployer`) | Supported | `deploy::outcomes` |
| Websocket subscriptions (every channel, including `l2`, `pac` and `sac`) | Supported | `live`, `client::native::Feed`, `client::web::Feed` |
| Websocket post (info reads and signed actions) | Supported | `live::Post`, `Feed::post` |
| Dwellir gRPC market streams (L2 book, BBO, trades, user fills, liquidation fills, L4 book) | Supported | `grpc`, `dwellir` |
| HyperEVM JSON-RPC (every method the docs list) | Supported | `client::evm::rpc` |
| HyperCore read precompiles (`0x0800` to `0x0814`) | Supported | `client::evm::precompiles` |
| CoreWriter (actions 1 to 17) | Supported | `client::evm::corewriter` |

### Not included

- `userDexAbstraction` and `agentEnableDexAbstraction`: deprecated, and mainnet no longer accepts them. `userSetAbstraction` and `agentSetAbstraction` replace them.
- The HIP-3 `star` operations, and actions signed with an SLH-DSA key (`setAuthState`): the docs mark them testnet only, and the crate does not target testnet. `account::auth_state` reads whether an account has such a key.
- The explorer's websocket. Its blocks and transactions are read over HTTP.
- `enableAlignedQuoteToken` and `disableAlignedQuoteToken`: the docs list them, but mainnet and testnet refuse both with `422 Failed to deserialize` for every shape, the answer for an action that does not exist. The crate keeps them, deprecated, until the node accepts them; `just testnet` fails when it does.

## Benchmarks

In the repository's own benchmarks of version 1.1.0 on an Apple M5 Max, against hypersdk, hyperliquid-sdk-rs, quicknode-hyperliquid-sdk, hyperliquid_rust_sdk (the official Rust SDK), @nktkas/hyperliquid, go-hyperliquid and the official Python SDK, df-hyperliquid-core parsed recorded mainnet websocket frames 2.4 times as fast as the next fastest (hypersdk), with the lowest p99 per frame and the fewest allocations, both with cargo's default release profile and with fat LTO. Fastest signing of the SDKs measured with the optional `secp256k1` feature, on the same C library go-hyperliquid uses: 12.4 us against go-hyperliquid's 15.6 us. The pure-Rust default signs faster than the other Rust SDKs: 17.2 us against hyperliquid_rust_sdk's 26.0 us (16.9 against 23.7 us with fat LTO), with hypersdk, hyperliquid-sdk-rs and quicknode-hyperliquid-sdk at 34 to 36 us. Round trips to the venue are about the same for every SDK that talks to it directly, because the network takes almost all of the time. To run them yourself, offline and without a key:

```sh
just bench-compare
```

| Measurement | df-hyperliquid-core | Fastest other SDK |
|---|---|---|
| Hash and sign one BTC order, median | 17.2 us (12.4 us with `secp256k1`) | go-hyperliquid 15.6 us |
| Build, sign and serialize the order body, median | 18.6 us (14.0 us with `secp256k1`) | hyperliquid_rust_sdk 27.0 us, go-hyperliquid 17.1 us |
| Websocket parse, recorded frames | 1,132,539 frames/s | hypersdk 469,438 frames/s |
| Websocket parse, `l2Book` frames | 813,421 frames/s | hypersdk 292,749 frames/s |
| Websocket parse, p99 of one frame | 2.8 us | hypersdk 4.8 us |
| Allocations per frame | 4.7 | hypersdk 7.7 |
| Info round trip (`l2Book`), median | 271.6 ms | hyperliquid_rust_sdk 265.1 ms (network bound) |
| Exchange round trip (refused order), median | 282.7 ms | hyperliquid_rust_sdk 277.7 ms (network bound) |

Measured on 2026-12-26 on mains power, version 1.1.0 (commit 81b06ea), each offline figure the median of 5 runs ([results](bench/results/2026-12-26-021427-apple-m5-max.md), [PDF](bench/results/2026-12-26-021427-apple-m5-max.pdf)). The results file starts with one table that has a row for every SDK and build. The round trips differ by less than the spread between requests and show parity, not a ranking. The method, fairness notes and how to submit your own results are in [bench/README.md](bench/README.md).

## Tests

```text
packages/core
├── src/**/tests       unit: decimals, rounding, encoding, signing, refusals, state machines
├── tests
│   ├── conformance    signatures match @nktkas/hyperliquid, the Python SDK and viem
│   ├── mocked         whole journeys through Client against a fake venue that checks every signature
│   ├── stack.rs       that a private key and its signatures leave nothing on the stack
│   ├── live           mainnet, read only: every read, websocket channel and HyperEVM read
│   └── testnet        every action signed by a new key with no account, so none can execute
├── fixtures           recorded venue answers
├── vectors            what other implementations produce
└── fuzz               the frame readers, the decimal readers and the two signing backends
```

The direct frame reader is also checked against 5,500 recorded mainnet frames in `bench/data` (books, fast books, bucketed books, best bid and offer, trades) by `just test`.

| Command | What it runs |
|---|---|
| `just check` | format, lint, unit, conformance, mocked, gRPC against recorded Dwellir messages, the browser transport in Node, docs; with and without `secp256k1`, and for wasm and Workers |
| `just live` | the live suite against mainnet, each answer held against its recording |
| `just testnet` | every action posted to testnet, alone and inside a multi-sig, and to `/core` with and without an SLH-DSA key, to see that the node hashes it as signed |
| `just cover` | line coverage of everything but the live suite |
| `just fuzz <target> <secs>` | one fuzz target (`decode`, `dec` or `backends`), on nightly with cargo-fuzz |

## Used in production

| Project | What it is |
|---|---|
| [tui.hip4.dev](https://tui.hip4.dev) | The Hyperliquid terminal: every account, market and protocol call, in one Rust binary |
| [Atlas](https://at.market) | Macro trading and global intelligence platform |
| [metalliq.xyz](https://metalliq.xyz) | Papertrade and cardboard side by side, hedged with a HIP-3 perp on Hyperliquid |

### Crates built on df-hyperliquid-core

| Crate | What it is |
|---|---|
| [df-papertrade-core](https://crates.io/crates/df-papertrade-core) | Rust SDK for papertrade.xyz |
| [df-elysium-core](https://crates.io/crates/df-elysium-core) | Rust SDK for Elysium and its HyperEVM bridge |
| [hip4-vanity](https://crates.io/crates/hip4-vanity) | Searches for an address that scores well against a set of criteria |

All dependents are listed on [crates.io](https://crates.io/crates/df-hyperliquid-core/reverse_dependencies).

### Built with df-hyperliquid-core?

Add the badge to your README and open an issue to be listed here:

[![Built with df-hyperliquid-core](https://img.shields.io/badge/built%20with-df--hyperliquid--core-0b1220)](https://dfurrer.com/products/df-hyperliquid-core)

```markdown
[![Built with df-hyperliquid-core](https://img.shields.io/badge/built%20with-df--hyperliquid--core-0b1220)](https://dfurrer.com/products/df-hyperliquid-core)
```

## Stability

- Versions follow [semantic versioning](https://semver.org). From 1.0.0, minor and patch releases never break the public API. A breaking change waits for 2.0.0 and is listed in [CHANGELOG.md](CHANGELOG.md).
- Enums, and the structs the crate returns, are `#[non_exhaustive]`: a new variant or field is not a breaking change, so a `match` needs a `_` arm. Structs you build yourself (order intents, plan contexts, transport, deploy payloads) are not, so a new field in one is a breaking change and waits for 2.0.0.
- Moving from 1.0.0: nothing public is removed. [MIGRATION.md](MIGRATION.md#from-10-to-11) lists what is deprecated and which results are different.
- Moving from 0.2, 0.1 or a 0.0.x beta: 1.0.0 has the same API as 0.2.8. [MIGRATION.md](MIGRATION.md) lists what to change, including every moved, renamed and removed item since 0.0.8.
- When Hyperliquid changes the shape of a request or answer, the fix ships as a patch release if the crate's public API can stay the same.
- Minimum supported Rust version (MSRV): 1.94, edition 2024. CI builds with the toolchain pinned in `rust-toolchain.toml`. The MSRV is raised only in a minor release, and the change is noted in the changelog.
- Questions and bugs: [GitHub issues](https://github.com/dennisfurrer/df-hyperliquid-core/issues).

## License

Versions 0.0.11-beta and later are licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Versions up to 0.0.10-beta were published under BUSL-1.1.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

<br>

<p align="center">
  <sub><sub><a href="https://dfurrer.com">DFU</a></sub></sub>
  &emsp;&emsp;&emsp;
  <sub><a href="https://dfurrer.com">dfurrer.com</a></sub>
  &emsp;&emsp;&emsp;
  <sub><sub><a href="https://dfurrer.com">df.hl</a></sub></sub>
</p>
