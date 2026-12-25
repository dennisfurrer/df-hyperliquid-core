# Contributing to df-hyperliquid-core

Bug reports, fixes and new parts of the Hyperliquid API are welcome. This page says how to set up the repository, what a change must pass, and where each kind of test goes.

Security problems are not reported in public issues: see [SECURITY.md](SECURITY.md).

## Before you start

- For a bug, open an [issue](https://github.com/dennisfurrer/df-hyperliquid-core/issues) with the crate version, the features you build with, the target (native, wasm, Workers), and the request and answer involved. Remove keys, API keys and addresses you do not want public.
- When the venue changes the shape of a request or an answer, an issue with the new answer is enough for a fix. A pull request that also adds the new answer as a fixture is better.
- For a new feature or a change to the public API, open an issue first and describe the change. From 1.0.0 a breaking change waits for 2.0.0 (see [Stability](README.md#stability)), so it helps to agree on the shape before the code is written.
- To share benchmark figures from your machine, use the [benchmark result](https://github.com/dennisfurrer/df-hyperliquid-core/issues/new?template=benchmark-result.yml) issue template.
- To have a project listed under "Used in production" or "Crates built on df-hyperliquid-core", open an issue with a link.

## Setup

| Tool | Why | How |
|---|---|---|
| Rust 1.94.1 with rustfmt, clippy, llvm-tools and the `wasm32-unknown-unknown` target | Pinned in `rust-toolchain.toml` | `rustup toolchain install` in the repository root |
| [just](https://github.com/casey/just) | Runs every check | `cargo install just` or your package manager |
| wasm-bindgen-cli 0.2.129, exactly | Runs the wasm tests in Node; must match the `wasm-bindgen` version in `Cargo.toml` | `cargo install wasm-bindgen-cli --version 0.2.129 --locked` |
| Node 22 | The wasm test runner uses it | Any installer |
| A C compiler | The `secp256k1` feature compiles libsecp256k1 | Xcode command line tools, `build-essential` or similar |

Optional:

- Nightly Rust and `cargo-fuzz` for `just fuzz`.
- `cargo-llvm-cov` for `just cover`.
- The benchmark harness has its own requirements: run `just bench-doctor`, and see [bench/README.md](bench/README.md).

## The check a pull request must pass

```sh
just check
```

This is what CI runs on every pull request: formatting, clippy on every feature combination that changes the code (default, `web`, `grpc`, `secp256k1`, wasm, Workers, and builds with no default features), the unit, conformance and mocked suites, the gRPC tests against recorded Dwellir messages, the browser transport in Node, and the docs with warnings as errors. A pull request that does not pass it is not merged.

Run single steps while you work, such as `just clippy`, `just test` or `just web`.

`just live` and `just testnet` are run by hand and are not part of the check. Run `just live` when your change reads a venue answer the live suite covers. It is read only.

## Rules the code follows

The workspace lints in `Cargo.toml` enforce most of these, and clippy fails on them.

- Prices and sizes are exact decimals (`Dec`). Floating point arithmetic is denied.
- The library does not panic: `unwrap`, `expect`, `panic!`, `todo!` and `unimplemented!` are denied outside tests. A panic would stop a Worker isolate or a browser app. Return an error instead.
- No `unsafe` code in the library. `lib.rs` forbids it.
- Every public item has a doc comment. The docs build fails on a missing one or a broken link.
- Enums and structs the crate returns are `#[non_exhaustive]`.
- One concept per file, roughly under 300 lines. A concept that needs several files gets its own folder, such as `trade/orders/`. Put new code in the module for its intent (`markets`, `account`, `trade`, `transfer`, `earn`, `deploy`, `live`, `client`, `utils`), as shown in the tree in the README.
- No new dependency without a reason in the pull request. The crate builds for wasm32 and Workers, and `just features` checks that `k256` is absent without `sign` and libsecp256k1 is absent without `secp256k1`.
- Secrets never reach `Debug`, `Display`, errors or logs. Private keys are wiped on drop. An API key in a URL or header is not printed.
- Formatting is `cargo fmt` with the repository's `rustfmt.toml` (120 columns).

## Tests

The tests are in layers. Add the test to the layer that matches what the change does, rather than many narrow tests.

| Layer | Where | What goes there |
|---|---|---|
| Unit | `packages/core/src/**/tests` | Decimals, rounding, encoding, signing, refusals and state machines |
| Conformance | `packages/core/tests/conformance`, with expected values in `packages/core/vectors` | Signatures and hashes that must equal what @nktkas/hyperliquid, the Python SDK or viem produce for the same action |
| Mocked | `packages/core/tests/mocked` | Whole journeys through `Client` against a fake venue that checks every signature |
| Stack | `packages/core/tests/stack.rs` | Whatever handles a private key: nothing of it may be left on the stack |
| Live | `packages/core/tests/live` | Mainnet, read only: each read, websocket channel and HyperEVM read, held against its recording |
| Fixtures | `packages/core/fixtures` | Answers recorded from the venue, read by the unit and mocked suites |

- Record fixtures from the venue instead of writing them by hand, and name the network in the file name when it matters (`_mainnet`, `_testnet`).
- Vectors come from another implementation. Say in the pull request which implementation and version produced them.
- No test may move funds. The live suite never posts to `/exchange`. The testnet suite signs with a new key that has no account, so nothing can execute.
- A change to how an action is signed needs a conformance vector. A wrong signature is answered by the venue with "User or API Wallet 0x... does not exist", which does not say what is wrong. `utils::sign::Breakdown` shows each stage of the signature for comparison.

## Documentation

Update in the same pull request:

- The doc comments of every item you change.
- `README.md` when you change features, examples, the module tree or what the crate supports.
- `CHANGELOG.md`: add your change under `## Unreleased` at the top, and create that heading if it is missing. Name the items that changed and what a user has to do.
- `MIGRATION.md` when a user has to change their code.

## Commits and pull requests

- Commit messages are one line, lowercase, with a type: `feat:`, `fix:`, `docs:`, `test:` or `chore:`, such as `fix: spot balance parse`.
- Keep a pull request to one change. Fill in the template.
- Versions and releases are made by the maintainer. Do not change the version in `Cargo.toml`.

## Conduct and license

Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md).

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate, as defined in the Apache-2.0 license, shall be dual licensed under MIT and Apache-2.0, without any additional terms or conditions.
