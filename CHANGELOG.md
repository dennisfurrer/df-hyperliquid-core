# Changelog

All notable changes to df-hyperliquid-core. Versions follow [semantic versioning](https://semver.org) from 0.1.0.

## 1.2.0-beta

Nothing public is removed or renamed. A beta: the venue's `/core` is on testnet only, and its spec may change again, so what the `slh` feature adds may change before 1.2.0.

Added:

- The `slh` feature, off by default: actions sent to `/core`, the venue's next write endpoint, which takes a second signature from an address that has set an SLH-DSA-SHA2-128s key, a signature scheme meant to hold against quantum computers (FIPS 205). Pure Rust, through RustCrypto's `slh-dsa`, on native targets and wasm. An SLH-DSA signature takes about 70 ms (Apple M5 Max, release build) and is 7,856 bytes.
- `account::SlhKey`: generate, back up (`to_bytes`), load (`from_bytes`), sign hedged or deterministically with the context `Hyperliquid`, prove possession for `setAuthState`, and sign a HyperEVM transaction for `eth_sendRawTransaction2`.
- `account::CoreSigner`: an ECDSA key and, once its address has set one, its SLH-DSA key, acting for an account (also as one of its API wallets), a subaccount or a vault (`utils::sign::core::ActsFor`). It is also a `Signer`, so the same `Client` sends to `/exchange` until a key is set.
- `Client::send_core`, `sign_core`, `send_core_user`, `set_slh_key` and `clear_slh_key`, for a client whose signer is a `CoreSigner`; `client::core` posts a signed body once.
- `account::SetAuthState`, the action that sets, replaces or clears the key, and `ActionKind::SetAuthState`, which only the address's own key signs (`Why::SignersOwnKey`).
- `utils::sign::core`: the payload both keys sign, the ECDSA digest, the key message, the HyperEVM message and the request body. Each reproduces the examples of the venue's reference program `hyperliquid-dex/slh-auth-example` (2026-12-24) byte for byte, SLH-DSA signatures included, and the testnet node recovers this crate's signer from each request in `just testnet`.
- `client::evm::rpc::eth::send_raw_transaction2` and `Rpc::send_raw_transaction2`.
- `msgpack::Value::Base64`: bytes as `bin` in msgpack and standard base64 in JSON, as `/core` writes an SLH-DSA signature; `utils::base64::encode`.
- `examples/quantum-safe-demo`: a page that runs the same steps on testnet twice, side by side. Pre-quantum: a browser wallet approves an agent, and the agent moves funds through `/exchange`. Post-quantum: an account whose ECDSA and SLH-DSA keys the page holds sets its SLH-DSA key, approves an agent, and the agent moves funds through `/core`. It shows each signature's size and signing time, where each key and value is kept, and every request. The signing is this crate compiled to wasm (`examples/quantum-safe-demo.rs` in the package).

Changed:

- A post to `/core` is weighed as an action by the rate-limit meter, never held back as a read, and the `offline` feature refuses it, as it does `eth_sendRawTransaction2`.
- `account::auth_state`'s docs describe `/core`.

## 1.1.2

No code changes to the crate.

- `market_maker` example: with `HL_SEND=1` it reads the account's position in the coin from `clearinghouseState` before quoting, so the skew and the position limit count a position already held; before, it started at zero. It also reads the `userFills` snapshot that opens each connection, so a fill made while the websocket was reconnecting moves the position; before, every snapshot was skipped and such a fill was lost. Each fill is counted once, by its trade and order id.

## 1.1.1

No code changes to the crate.

- The crates.io description and the README say that the pure-Rust default signs faster than the other Rust SDKs benchmarked, instead of level with the fastest of them. The figures are those of 1.1.0's results file, `bench/results/2026-12-26-021427-apple-m5-max`.
- `bench/README.md`: every table is from that run. Its detailed tables were still those of 2026-11-28.

## 1.1.0

Nothing public is removed or renamed. [MIGRATION.md](MIGRATION.md#from-10-to-11) lists what is deprecated and which results are different.

Security:

- TLS: rustls-webpki is held at 0.103.16 or later for every program that depends on this crate. Earlier versions accept certificates under emSign intermediates whose private keys are public (RUSTSEC-2026-0382), so someone on the network path could have read and changed what goes to the venue. webpki-roots is held at 1.0.12, without the root those came under (RUSTSEC-2026-0381), rustls at 0.23.46, tokio at 1.53.3, and serde_json at 1.0.157, which no longer overflows the stack on a crafted answer (RUSTSEC-2026-0650).
- Signing uses k256 0.14, whose arithmetic takes the same time for every key on every target (RUSTSEC-2026-0387 has no fix for 0.13). The signatures are the same bytes. k256 0.13 stays in the build for `account::address_of_public_key`, whose argument is its type; it never holds a private key.
- `LocalKey` keeps the key in one place on the heap, so moving it copies no secret, and is wiped on drop, as before. The stack that making a key and signing used is overwritten after each. Before, copies of the key stayed there after the `LocalKey` was dropped, and so did the one-time number of a signature made with k256, which with the signature gives the key. A test reads the stack to hold this.
- `offline` also refuses an action posted over a websocket (`live::Refused::Offline`). It covered HTTP alone.
- No signed body is sent on to another address: the native client follows no redirect and sends nothing again by itself, and the browser client treats a redirect as an answer. A client given to `Native::with_client` does as it was built.
- `utils::sign::eip712::typed::read` shows only what is hashed. A key the type does not list was shown as if it were part of what is signed.

Fixed, signing:

- A multi-sig action was refused by the venue when a signature in it had an `r` or `s` starting with a zero digit, which 18% of signatures do. Both are written as numbers now, without leading zeros.
- User-signed actions inside a multi-sig (a transfer, a withdrawal, an approval) were signed as L1 actions. Each signer signs the action's own typed data with the multi-sig account and the outer signer in it: `MultiSig::user_signed`, `UserAction::multi_sig_typed`. `userSetAbstraction` and `sendToEvmWithData` are written as the node hashes them there, which differs from how they are posted alone.

Fixed, money:

- USDC from HyperEVM to Core: `Linked::to_core` built a transfer to USDC's system address, which is not credited. It is refused now. `transfer::usdc_to_core` builds the two calls that work, an `approve` for Circle's deposit wallet and its `deposit`. USDC out of Core crosses by `Ctx::to_evm` like any other token.
- `trade::orders::scale` left out what did not divide evenly between the rungs. It goes a lot at a time to the first ones, so the orders add up to the size.
- An outcome trade's fee is never below zero: outcomes pay no maker rebate.
- `earn::lending::still_borrowable` counts what is supplied, which backs a borrow, and the venue's borrow caps. `borrowable` counted tokens only held.
- `Standing::usable`: portfolio margin uses the venue's own figure for a token, borrowing included, and lends USDT0 as well as USDC; a quote the pool does not list is paid from spot; an account with DEX abstraction draws a dex's collateral from spot when it is not USDC, and `Standing::balances` lists it so.
- Subaccounts are no longer refused spot and outcome orders, `scheduleCancel` and `userOutcome`, which the venue takes for them. A subaccount's money moves by an action that names it: `UsdClassTransfer::for_sub_account` and `AgentSendAsset::from_sub_account` are new beside `SendAsset::from_sub_account`. `AccountRef::refuses` still refuses one planned as for the master, which would move the master's money.
- `Ctx::usd_send` is refused for a unified account, as the venue does; `Ctx::send_token` sends its USDC. A withdrawal of 1 USDC or less is refused: the fee takes all of it.
- A take profit or stop loss is compared with the price it exits from after rounding, so one that rounds onto the wrong side is refused before it is signed. A trailing stop is for perps alone, and one that closes a short may trail by more than 100%.
- `MarginTable::max_leverage_at` gives a notional exactly on a tier's lower bound the tier below, as the venue does.

Fixed, websocket:

- A connection that takes no more bytes no longer stops the native feed: reading, pings and the silence rule go on, and a socket the network has dropped is given up and redialled. A dial takes 10 seconds at most (`live::MAX_DIAL_MS`). Timers count time asleep and do not follow a clock that is set back.
- One subscription the venue does not serve no longer keeps the whole feed down. The venue closes the socket without a word on a `bbo`, `l2Book`, `trades` or `candle` of a coin it does not list, such as a settled outcome. The session sends what a socket closed on after everything else, and once three sockets have closed on the same coin with the rest answered it stops sending what is on that coin, and names it: `Retry::suspect`, `Retry::held`, `Session::held`. One refused in words is not sent again.
- A post whose caller gave up before the feed took it up is not sent. An answer that cannot be read frees its place among the posts in flight, and so does one that has not come in a minute.
- Reconnecting stays inside 30 new connections and 2000 messages a minute. The native socket sends each message at once (`TCP_NODELAY`). A close without a reason names its code.
- `live::Store`: after a reconnect, a snapshot that overlaps the history held is added to it instead of replacing it; a clearinghouse read older than the one held is dropped; the fast five-level book does not replace the full one (`markets::Book::fast`); a settled outcome's context is removed; `Store::refused` and `Store::sync` keep the store's channels in step with what the session still asks for.

Fixed, HTTP and limits:

- A request counts against the minute when it is sent, not when it is answered, so a burst of requests no longer passes the limit unseen. What a read adds for the items it lists still counts when the answer arrives, so a burst of long answers can pass it. Reads sent elsewhere with `Client::with_info_url` have a limit and a pause of their own (`Client::info_spent`): a 429 from a provider no longer holds back orders. A clock set back does not close the gate.
- `userNonFundingLedgerUpdates` counts what it returns. `RateLimit::remaining` counts requests bought with `reserveRequestWeight`.
- `Client::warm` warms the venue's own host, which orders go to, wherever reads go. `keep_warm` with no pause no longer panics.
- An unreachable venue's error says why, down to the system's own words: `error sending request: client error (Connect): ...`. A new connection takes 10 seconds at most, shared between the addresses the name has (`native::CONNECT_TIMEOUT`). In the browser a request gives up after 30 seconds (`web::TIMEOUT_MS`).

Fixed, reads and the rest:

- HyperEVM: a block not yet made, which some nodes answer `pending` with, reads, its hash and producer zero. The ABI decoder limits how often it reads the same bytes, so a small answer with shared offsets cannot take all memory, and types and signatures the ABI does not have are refused.
- gRPC: a graceful `GOAWAY` lets the call finish; a request larger than the server's window waits for room; an interim answer is skipped; a gRPC status is read before the HTTP one; HTTP 429, 502, 503 and 504 are worth trying again (`GrpcError::resubscribe`).
- `client::workers::Stream::open` returns once the call has gone out and gives up after 30 seconds; dropping it part way closes the socket; `stop` also drops messages not yet taken.
- `Dec::checked_mul` gives a product that fits even when its digits pass 128 bits on the way; it gave `None`. Values near the largest a `Dec` holds compare in the right order. `Json::parse` takes time in proportion to a large object's size, not to its square, and `Json` reads through serde.
- A vault with a relationship this build does not know reads (`Relationship::Other`). `perps::funding_history_range` pages from the last settlement it has. An `internalCancel` reads as canceled. An open interest cap under 1000000 millionths (1 USDC), a dex named `spot`, and an outcome's `date` that has passed or is over 366 days ahead are refused, as the venue refuses them.

Added, trading:

- Fast cancels: `Cancel::fast`, `CancelByCloid::fast`.
- Priority fees: `PlaceOrder::prioritized` with a `PriorityRate`, for `Alo` and `Ioc` orders.
- TWAPs of up to 7 days, that wait for a price (`Twap::starting`) and are held to one (`Twap::no_worse_than`). `live::TwapState` reads both back (`trigger`, `stop_px`).
- `trade::margin::top_up`: margin added to an isolated position until it is at the leverage wanted (`topUpIsolatedOnlyMargin`).
- A builder's fee split among up to five others: `Builder::sharing`, `SubBuilder`.
- `perps::max_market_order_ntls`: the largest market order the venue takes at each leverage.
- `Client::expiring_after`: every L1 action the client signs alone carries `expiresAfter`; `Client::send_expiring` for one. `Client::sign`, `sign_at` and `sign_user` give the signed body without sending it, for `Post::action`. `client::status::exchange_status` reads the venue's clock, which judges the expiry, and `ExchangeStatus::ahead_ms` compares it with the program's.
- `SendError::may_have_landed`, and on `ApiError` and `TransportError`: whether an action that failed may be on the venue all the same.

Added, multi-sig:

- `Client::send_multi_sig` and `send_multi_sig_expiring`, `MultiSig::user_signed`, `body_expiring`, `typed_expiring` and `payload_digest_expiring`. `account::multi_sig_signers` reads who signs for an account.

Added, account:

- `SetDisplayName`, `RegisterReferrer`, `SubAccountModify` (renames a subaccount), `SpotUser` (whether spot dust is sold), `EvmUserModify` (big or small HyperEVM blocks) and `UserPortfolioMargin`.
- Reads: `sub_account_states` (every subaccount on every dex, in one read), `legal_check`, `is_vip`, `auth_state`, and `history::user_twap_slice_fills_by_time`.
- `Standing::unified_ratio`: how near liquidation a unified account is. `SpotBalance::borrowable`, and the shares of its borrow and supply caps a portfolio margin account uses.
- `UserFees` reads the linked staking account, fee trials and what each tier's trial takes. Seven more kinds of `Delta` in the ledger.

Added, earn:

- Leading a vault: `CreateVault`, `VaultModify`, `VaultDistribute` (which also closes one), `vaults::created`, `vault_summaries`, and `VaultDetails::portfolio`.
- Linking a staking account to a trading account: `LinkStakingUser`, `StakingLinkDisableTradingUser`.
- `lending::user_interest`, and `lending::USER_SUPPLY_CAPS`: how much of a collateral backs one account's borrowing. `votes::validator_l1_votes`, and `ValidatorL1Vote` for a validator's signer.

Added, client, deploys and transfers:

- `client::explorer`: a block, a transaction by its hash with why the venue refused it, and an address's latest.
- `client::gossip`: the auctions for a place at the head of a node's gossip queue, `GossipPriorityBid`, and the root peers.
- `PerpDeploy::SetFeeTrialsDisabled`, `SetFundingPremiumFormulas` and `SetExternalPerpPxBounds`. `PerpDex` reads the last two back.
- `transfer::usdc_routing`: whether the venue's interface sends USDC by its bridge or by CCTP. `erc20::allowance`.
- `Feed::next_arrived`: an event with when it arrived and its text. `Feed::queued`: how many wait to be read. `Spent::rate_limit_remaining`: what the venue says is left.

Changed:

- The pure-Rust default signs faster, on k256 0.14 with its precomputed tables: 17.1 us instead of 25.9 us for one order, and 29.3 us instead of 81.2 us to recover a signer (Apple M5 Max, `just bench`, one after the other). With `secp256k1` a signature takes 12.3 us instead of 12.0 us, for the stack that is now overwritten, and recovery takes as long as before.
- `Store::mid` takes whichever of the book and `allMids` was heard later. It took the book's while there was one, however old.
- Doc comments say what `agentSetAbstraction`, `sendAsset` and subaccount transfers take on a unified account, from the venue's own refusals.
- `Network::usdc()` as a `SpotToken` carries its link to HyperEVM, so `Ctx::to_evm` takes it without a `spotMeta` read.

Deprecated: `ActionKind::ALL` and `PerpKind::ALL` (use `all()`, which lists the new ones too), `lending::borrowable`, `transfer::Refused::Usdc`, and `SubRefusal::Spot`, `Outcome`, `MarketUnknown` and `ScheduleCancel`, which are no longer given.

Tests: 70 more signatures held to @nktkas/hyperliquid 0.33.3 and the Python SDK 0.24.0. `just testnet` also signs every user-signed action, and each action again inside a multi-sig. `just live` covers every read, waits when the venue asks it to, and compares every entry of a list with its recording, where one empty entry used to hide the others.

## 1.0.0

- First stable release. The API is the same as 0.2.8. From 1.0.0, minor and patch releases never break the public API; a breaking change waits for 2.0.0.

## 0.2.8

Added:

- Feature `grpc`: gRPC server-streaming calls, written for Dwellir's `MarketStreaming` service (the venue's websocket channels as gRPC streams). No I/O and no dependencies; builds on native targets and wasm32.
  - `grpc::Call`: one call, its host, path, metadata and request, with constructors for `StreamL2Book` (`Call::l2_book` with `L2BookRequest`: coin, levels, `nSigFigs`, `mantissa`, `strict`), `StreamBbo`, `StreamTrades`, `StreamUserFills`, `StreamLiquidationFills` and `StreamL4Book`. `Debug` names the metadata headers without their values, which hold the key.
  - `grpc::Conn`: HTTP/2, HPACK and gRPC framing for one call, with no I/O and no clock. The owner of a TLS socket writes `Conn::output`, feeds every byte read to `Conn::feed` and gets `Event::Message` and `Event::End`. Settings are acknowledged, pings answered and the receive windows topped up as data is read. It starts with the HTTP/2 preface and needs no ALPN. Ported from Atlas's relay, where it runs in a Cloudflare Worker because the common HTTP/2 crate reads the system clock.
  - `grpc::GrpcError` and `grpc::Code`: a call's end as a typed error, with the gRPC status code and message from the trailers, an HTTP status, a reset, `GOAWAY`, a protocol fault, a connection fault or an unreadable message. `GrpcError::resubscribe` says whether making the call again may work: true for `ABORTED`, `UNAVAILABLE`, `DEADLINE_EXCEEDED` and a closed connection, false for a refused request or key.
  - `grpc::market`: each message read into this crate's types. `L2BookUpdate` is a `markets::Book` and the block number; `BboUpdate` a `live::Bbo` and the block number; `TradesUpdate` one block's `markets::Trade`s with every address on each side; `FillsUpdate` one block's `account::history::Fill`s with each fill's account, builder and the message's sequence number; `L4BookUpdate` a snapshot of every resting order with its owner (`L4Order`), or one block's changes kept as the node's JSON with the block's number and time. Prices and sizes are exact `Dec` values. Unknown fields are skipped.
  - `grpc::proto`: the protobuf wire format the calls use: a `Reader` over a message's fields (varints, length-delimited values, fixed-width values to skip) and a `Writer`.
- `client::native::grpc::Stream` (features `native` and `grpc`): a call over TCP and TLS (tokio-rustls with ring and the webpki roots, the same versions reqwest and tokio-tungstenite already bring), with no ALPN. `Stream::next` gives each message's bytes and `Stream::next_as` reads it as a `grpc::market` type; both are cancel safe.
- Feature `workers` (implies `web` and `grpc`): `client::workers::Stream`, the same call over a socket from `connect()` in the Workers module `cloudflare:sockets`, with `secureTransport: "on"` and no ALPN. A `Stop` handle ends it from elsewhere in the Worker, and dropping it closes the socket. It never reads the clock. A browser build without the feature does not import `cloudflare:sockets`; `just features` checks that.
- `dwellir`: Dwellir's endpoints as constants and URL builders: `GRPC_HOST`, `GRPC_PORT`, `KEY_HEADER` (`x-api-key`), `MARKET_STREAMING`, `book_ws_url(key)` for the order book websocket (the venue's own protocol, so `Feed::start_at` runs a `Session` over it) and `info_url(key)`. Characters that could change a URL's path are dropped from the key.
- `Client::with_info_url(url)`: every read goes to `url` instead of the network's `/info`, such as `dwellir::info_url(&key)`; actions still go to the venue's `/exchange`. `Client::info_url` gives where reads go.
- Example `dwellir_book` (features `native` and `grpc`): streams BTC's book over gRPC for a number of seconds and prints books a second, levels a side and blocks skipped. It reads `DWELLIR_API_KEY` and never prints it.

Measured for BTC on 2026-12-01: `StreamL2Book` sent 14.1 books a second with 20 levels a side, about 100 ms earlier at the median than the same book on Dwellir's websocket; `StreamBbo` sent about 8 frames a second. Dwellir's websocket sends a full 20-level `l2Book` on every block, about 14 a second for BTC, and answers no `ping`.

Tests: the protobuf reader and writer, HPACK against RFC 7541's examples, `Conn` against frames written by hand (messages split across frames and reads, padding, continuation, window updates, every way a call ends), each call's request bytes, and messages recorded from Dwellir on mainnet in `fixtures/dwellir` (two BTC books, three tops of book, three trade messages, two fill messages, two liquidation messages and a ZETA L4 snapshot and diff) read into their types. An ignored test streams five seconds of BTC's book from Dwellir over the native stream when `DWELLIR_API_KEY` is set.

## 0.2.7

No code changes to the crate.

- The crates.io description and the README state the signing results like with like: the fastest signing of the SDKs benchmarked with the optional `secp256k1` feature, on the same C library go-hyperliquid uses, and a pure-Rust default level with the fastest other Rust SDK (hyperliquid_rust_sdk). The figures are those of 0.2.6's results file, `bench/results/2026-11-28-001007-apple-m5-max`.

Benchmark harness in `bench/`:

- The PDF's signing tiles and `just bench-share` compare like with like: the default build (k256, pure Rust) against the fastest other Rust SDK and the SDKs that do not use C, and the `secp256k1` build against the SDKs that sign with libsecp256k1 (go-hyperliquid built with cgo, the Python SDK with coincurve). Before, both builds were compared against the fastest signer of any kind, which put a pure-Rust build next to a C library.

## 0.2.6

Added:

- `utils::sign::Breakdown`: every stage of an L1 signature in the order it is built, from the same encoders `L1Action::digest` and `L1Action::body` use: the msgpack bytes, the action hash over them with the nonce, the vault and an optional `expiresAfter`, the EIP-712 payload a wallet is asked to sign, and the digest. `Breakdown::of` and `Breakdown::expiring` build it; with the `sign` feature, `recover(&signature)` gives the address a signature recovers to over that digest. Useful when the venue answers "User or API Wallet 0x... does not exist": that answer means the address it recovered is not one it knows, and comparing these stages with another SDK's, or the recovered address with the key's, shows where they differ.
- `utils::sign::agent_digest(connection_id, network)`: the phantom agent's digest under `Domain::EXCHANGE`.
- Examples: `quickstart` (what is listed, every mid, BTC's book and candles, and with `HL_ADDRESS` an account's state; no key) and `market_maker` (two post-only quotes on BTC from the live touch, requoted as one `batchModify` over the websocket, with a position and loss limit, the dead man's switch, cancel on exit, a watchdog, and the time each stage of a requote takes). By default the market maker reads mainnet and signs every requote for testnet without sending it; `HL_SEND=1` trades on testnet. When the venue answers "does not exist" it prints the likely causes, the nonce, vault, expiry and network it signed with, each `Breakdown` stage and the recovered address next to the key's, never the key. `packages/core/examples/README.md` describes every example.

Changed:

- Signing an L1 action hashes the EIP-712 domain separator, the agent type hash and the source string from constants instead of for each signature, so the digest takes two keccak blocks instead of eight: about 1.8 us to 0.75 us on an Apple M5 Max, and about 1 us off each signature with either backend. The bytes signed are the same; tests hold each constant to the value it replaces. Nothing in k256 or libsecp256k1 changed.
- The workspace lint for `unsafe_code` is `deny` instead of `forbid`, so the market maker's macOS thread priority module can allow it. The library still forbids it, in `lib.rs`.

Benchmark harness in `bench/`:

- `just bench-compare` also measures hyperliquid-sdk-rs 0.1.2, quicknode-hyperliquid-sdk 0.1.9, hyperliquid_rust_sdk 0.6.0, @nktkas/hyperliquid 0.33.3 (Node) and go-hyperliquid 0.47.3, each pinned by its own lockfile. The TypeScript and Go rows are skipped with a note when Node 22.12 and pnpm, or Go, are missing, and the QuickNode rows when `protoc` is missing. `just bench-doctor` lists node, pnpm, go and protoc.
- `--profile release|release-lto|both` builds the Rust rows with Cargo's `release` profile, with a `release-lto` profile (fat LTO, one codegen unit), or both, and reports each.
- Each results `.md` starts with one table that has one row per SDK and build, numbers only: signing median and p99, build + sign + body, parse rate, parse p99, allocations per frame, the two round trips and the live frame age.
- A row whose signature differs from df-hyperliquid-core's no longer stops the run: it is timed and named as failing in the signing table. A competitor whose program fails is noted under Skipped.
- `just bench-share` gives df-hyperliquid-core's speed divided by each competitor's, for parsing and for signing, in at most 280 characters; a figure below 1 means that competitor was faster. The PDF's headline tiles compare against the fastest other SDK on each test instead of hypersdk.

## 0.2.5

No code changes to the crate. Benchmark harness in `bench/`:

- Each results file records the power source and energy mode (`pmset` on macOS, `/sys/class/power_supply` and the ACPI platform profile on Linux). The runner warns when it runs on battery or in low power mode, the `.md` and `.pdf` show the warning, and `just bench-share` repeats it.
- On macOS the benchmark programs ask for the user-interactive quality of service on every thread that does timed work, so the scheduler keeps them on performance cores more reliably. The Python SDK's main thread does the same.
- `just bench-share` says "df-hyperliquid-core only, no comparison" for a run without competitors, and "no hypersdk comparison" for a run without the hypersdk row.

## 0.2.4

No code changes. The README's benchmarks are from the reproducible harness in `bench/` (`just bench-compare`, offline, no key needed), at the tag `bench-2026-11-27`.

## 0.2.3

Added:

- Feature `secp256k1`: on native targets, signing and recovery go through libsecp256k1 (the C library Bitcoin Core uses) instead of k256. Signing takes about half the time and recovery about a fifth, with the same bytes: both follow RFC 6979 and give low-s signatures, and recovery refuses the same signatures (a high `s`, a bad `v`, an `r` or `s` out of range). Tests and a fuzz target compare the two backends. Each key gets its own libsecp256k1 signing context, blinded with 32 bytes from the operating system's random source, and the key is wiped on drop. The build needs a C compiler for the target. Off by default; no effect on wasm.
- `Signer::signature_is_known_good`, `false` by default. When `true`, `Client::send` and `Client::send_user` do not recover the signature before posting it in a release build. `LocalKey` returns `true`, since it signs with the key its address comes from; a wallet, remote signer or hardware module must keep `false`. With k256 this takes about 80 us of CPU off every order sent with a local key.

Changed:

- `live::decode` reads `l2Book`, `trades` and `bbo` frames straight from the text when they are in the venue's compact layout, and reads every other data frame in one pass instead of two. A frame in any other spelling, and every frame that does not read, goes through the previous two-pass reader, so results and error messages are unchanged. Tests check that the readers give the same frame for every recorded frame, every cut of one, a set of changed copies and 5,500 mainnet frames in `bench/data`, and a fuzz target checks that `decode` gives the same answer as the two-pass reader for any text. On the recorded mainnet corpus, about 4.3 times as many frames a second as 0.2.2, with a third of the allocations on `l2Book`.
- `Dec::parse` reads up to nineteen digits in a `u64` before falling back to the `i128` reader, and `Address` reads hex through a lookup table. Same results.
- `Subscription::L2Book` documents how often the venue sends a book: without `fast`, BTC came about every 7 s on mainnet in November 2026, though the venue's docs say at most every 0.5 s.

## 0.2.2

Changed:

- `client::Method` (`Get`, `Post`) is no longer `#[non_exhaustive]`. A `Transport` you write has to send every method the crate asks for, so it matches on `Method`, and a `_` arm there could only fail at run time. Found moving Atlas to 0.2.

## 0.2.1

Found while moving df-elysium-core, df-papertrade-core and hip4-tui to 0.2.

Added:

- `Order::new(asset, side, price, size, order_type)`: an order from an `OrderType` already chosen, so code that keeps an order's type can rebuild it without matching on `OrderType`.
- `BuilderFee::allowed_on(kind)`: `Err(OverCap)` when a fee is over the builder cap of an order of `kind`, so callers no longer build an `OverCap` themselves.

Changed:

- `client::evm::Fees` and `client::evm::NodeError` are no longer `#[non_exhaustive]`: callers build both, the fees for a transaction and a JSON-RPC error, whose fields the JSON-RPC spec fixes. Struct literals work again.

## 0.2.0

Public enums and the structs the crate returns are `#[non_exhaustive]`, so later 0.2.x releases can add a variant or a field without a breaking change. No behaviour changes and nothing is removed. [MIGRATION.md](MIGRATION.md#from-01-to-02) lists what to change and which types stay exhaustive.

Changed:

- 143 enums are `#[non_exhaustive]`: a `match` on them outside the crate needs a `_` arm. `Side`, `OutcomeSide`, `Round`, `Json`, `Dex`, `Network`, `Readiness`, `OrderLookup`, `ExchangeResponse` and `Status` are not, since they cannot gain a variant.
- 185 structs with public fields are `#[non_exhaustive]`: answers, frames, decoded reads, plans and errors. Outside the crate they are read, not built; build one in a test from the venue's JSON with serde. The 39 structs callers build (plan contexts, order intents, transport, HyperEVM calls, deploy and validator payloads, signing domains, socket settings) keep their struct literals.

## 0.1.1

Every L1 action checked on testnet, and the units of irreversible deploy fields confirmed on chain.

Added:

- `just testnet` (`tests/testnet`): signs every L1 action in `vectors/` with a new key that has no account, posts it to testnet, and requires the node to recover that key's address. 159 actions pass, including every action that was built from the docs alone: `trailingStop`, `cDeposit2`, `setTokenAnnotation`, `setDeployerLabel`, `setFundingClamps`, `setDeployerFees`, the `normal` margin mode and a removed open interest cap.
- `Template::parse`, which returns `VersionTooLarge` for a template version past 255.
- Doc comments that name the unit of every irreversible deploy field, each confirmed against mainnet or testnet deploys and the state they produced: `commission_bps` is basis points (500 is 5%), `initial_wei` and every `maxGas` are HYPE wei with 8 decimals, genesis amounts are the token's wei, open interest caps are millionths of the collateral token, and `spotDeployState` balances are whole tokens with only `totalGenesisBalanceWei` exact.

Changed:

- Annotation lengths (`setTokenAnnotation`, `setPerpAnnotation`) are counted in UTF-8 bytes, as the venue counts them: testnet refused a 6-character, 18-byte display name. Text the venue would refuse is now refused before signing.
- HIP-4 keyword errors say bytes, which is what they always counted and what the venue counts.

Deprecated:

- `SpotDeploy::EnableAlignedQuoteToken` and `SpotDeploy::DisableAlignedQuoteToken`: mainnet and testnet refuse both for every shape.
- `Template::classify`, which drops a version past 255 without an error. Use `Template::parse`.

Documented:

- `ValidatorProfile::node_ip` and `ProfileChange::node_ip` must be IPv4: the node refuses an IPv6 address.
- A later `userGenesis` for the same address replaces its amount, and `setDeployerTradingFeeShare` only takes a strictly lower share.

## 0.1.0

The first stable release: full parity with the Hyperliquid API docs, every public item documented, and benchmarks.

Added:

- Info: `perpAnnotation`, `perpConciseAnnotations`, `approvedBuilders`.
- Orders: trailing stop orders.
- Transfers and staking: `sendToEvmWithData`, `hip3LiquidatorTransfer`, `cDeposit2`, `claimRewards`.
- Account: `reserveRequestWeight`, `convertToMultiSigUser`.
- HIP-4 outcomes: `mergeQuestion`, `negateOutcome`.
- Spot deploy: every `spotDeploy` sub-action, the freeze actions and `finalizeEvmContract` (`deploy::spot`).
- HIP-3 deploy: every `perpDeploy` sub-action (`deploy::perp`).
- Validator actions: `validatorL1Stream`, `authorizeAqav2Role` (`deploy::aligned`), `CValidatorAction` and `CSignerAction` (`earn::validator`).
- Websocket: the `l2`, `pac` and `sac` channels, and `L2Diff::apply` to keep a book from `l2` diffs.
- HyperEVM JSON-RPC: `net_version`, `web3_clientVersion`, `eth_syncing`, block reads by hash, block receipts, transaction counts, transactions by block and index, and system transactions.
- Conformance vectors from @nktkas/hyperliquid 0.33.3 and hyperliquid-python-sdk 0.24.0 for every new signed action.
- Benchmarks against hypersdk and the official Python SDK in `bench/`.
- Doc comments on every public item, enforced with the `missing_docs` lint.

Not included: `userDexAbstraction` and `agentEnableDexAbstraction` (deprecated, no longer accepted by mainnet) and the testnet-only HIP-3 `star` operations.

## 0.0.12-beta

- Crate description names HIP-4 deploys instead of deploy as a whole.
- Examples: signed order, websocket subscription, HIP-4 order and a wasm build.

## 0.0.11-beta

- License changed from BUSL-1.1 to MIT OR Apache-2.0.
- The crate links to its repository and docs.rs.

## 0.0.10-beta and earlier

Published under BUSL-1.1. See the [GitHub releases](https://github.com/dennisfurrer/df-hyperliquid-core/releases).
