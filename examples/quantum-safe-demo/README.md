# Pre-quantum and post-quantum signing

The same operations on Hyperliquid testnet, side by side:

- Pre-quantum: your browser wallet signs, and the request goes to `/exchange`.
- Post-quantum: an ECDSA key and an SLH-DSA key made in the page sign, and the request goes to `/core`.

All hashing and signing is done by `df-hyperliquid-core` compiled to wasm (`packages/core/examples/quantum-safe-demo.rs`).

```sh
pnpm install
pnpm dev
```

Needs Rust with the `wasm32-unknown-unknown` target and `wasm-bindgen-cli` 0.2.129.

The page keeps the post-quantum keys and the agent keys in the browser's local storage, unencrypted, so they survive a reload. Use testnet funds only. Once the SLH-DSA key is set, the account can only act with it: clearing the browser's storage loses the account.
