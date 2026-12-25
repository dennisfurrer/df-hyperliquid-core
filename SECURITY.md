# Security policy

df-hyperliquid-core signs orders, transfers and withdrawals with private keys. A fault in it can lose funds, so security reports are handled before other work.

## Supported versions

| Version | Security fixes |
|---|---|
| 1.x, latest minor | Yes |
| 0.2.x | No. 1.0.0 has the same API as 0.2.8, so updating is a version change only |
| 0.1.x and earlier | No |

A fix ships as a patch release on the latest 1.x minor, with a GitHub security advisory and a [RustSec](https://rustsec.org) advisory when the fault affects users.

## How to report a vulnerability

Do not open a public issue, discussion or pull request for a vulnerability.

Report it privately in one of two ways:

- GitHub: [report a vulnerability](https://github.com/dennisfurrer/df-hyperliquid-core/security/advisories/new) on this repository.
- Email: contact@dfurrer.com, with "security" in the subject.

Include:

- The crate version, the features you build with, and the target (native, wasm, Workers).
- What happens and what you expected, with code or the request and answer that show it.
- What an attacker needs to exploit it and what they gain.

Do not send private keys or API keys you use. Use a new key with no funds to show the problem.

## What happens after a report

- You get a reply within 3 working days saying whether the report is accepted as a vulnerability.
- An accepted report is fixed in private. You are told when the fix is planned and are sent the patch to check if you want.
- The release, the advisory and the credit to you (unless you ask not to be named) are published together. The target is 30 days from the report, sooner for faults that can lose funds.

## What is in scope

Faults in this crate, for example:

- A signature over different bytes than the action the caller built, such as a wrong field order, type, nonce, vault address, expiry or network in what is hashed.
- A private key, API key or signature reaching logs, errors, `Debug` or `Display` output, or staying in memory after the key is dropped.
- Signing for mainnet when the caller chose testnet, or the reverse.
- The `offline` feature letting a signed request, a signed websocket post or a raw HyperEVM transaction leave the process.
- Decimal parsing or rounding that changes a price or size in a signed order.
- A crafted answer or websocket frame from the venue or a node that causes a panic, unbounded memory use, or a wrong value in a parsed type.
- TLS that accepts a certificate it should refuse.

Not in scope:

- Faults in Hyperliquid itself, its API or its nodes. Report those to Hyperliquid.
- Faults in a dependency (k256, libsecp256k1, rustls, reqwest, tokio-tungstenite and others) that this crate does not make worse. Report those to the dependency, and tell us if this crate needs to change its version.
- Losses from trading decisions, including those made by the examples. The `market_maker` example trades on testnet only when `HL_SEND=1` is set.
- A key exposed by the program that uses this crate, for example through its own logging or storage.
- The benchmark harness in `bench/`, which is not published.

## How the crate protects keys

- The library has no `unsafe` code (`#![forbid(unsafe_code)]` in `lib.rs`).
- A `LocalKey` stays in one place in memory, is wiped when dropped, and its `Debug` output does not show it. The stack that making a key and signing used is overwritten after each, and a test reads the stack to check that nothing is left.
- An API key passed for Dwellir is not shown in `Debug` output and is never printed by the examples.
- The `offline` feature, for a dependent's test build, makes the transports refuse anything signed before it is sent, over HTTP and the websocket.
- A signed body is sent once, to one address: the native client follows no redirect and does not send again by itself.
- The versions of rustls and rustls-webpki under the native transports are held at ones without a known advisory, for every program that depends on the crate.
- Conformance tests hold signatures to the values @nktkas/hyperliquid, the Python SDK and viem produce, and a fuzz target holds k256 and libsecp256k1 to the same signatures and recovered addresses.
