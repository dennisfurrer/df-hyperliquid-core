//! The signing behind `examples/quantum-safe-demo`, a page that does the same steps on testnet twice:
//! pre-quantum, where a browser wallet approves an agent and the agent moves funds through
//! `/exchange`, and post-quantum, where an account with an ECDSA key and an SLH-DSA key, both held in
//! the page, approves an agent and the agent moves funds through `/core`. This module only builds
//! and signs; the page sends every request itself, so it can show each one.
//!
//! Build it with
//! `cargo build -p df-hyperliquid-core --release --example quantum-safe-demo --no-default-features --features sign,web,slh --target wasm32-unknown-unknown`
//! and bind it with `wasm-bindgen --target web`. `pnpm dev` in `examples/quantum-safe-demo` does both.

#[cfg(target_arch = "wasm32")]
mod wasm {
    use df_hyperliquid_core::Network;
    use df_hyperliquid_core::account::{ApproveAgent, CoreSigner, LocalKey, SLH_SECRET_KEY_LEN, Signature, SlhKey};
    use df_hyperliquid_core::transfer::{AgentSendAsset, Amount, SendAsset, SpotSend, Withdraw3};
    use df_hyperliquid_core::utils::sign::core::ActsFor;
    use df_hyperliquid_core::utils::sign::core::SLH_SIGNATURE_LEN;
    use df_hyperliquid_core::utils::sign::{L1Action, UserAction};
    use df_hyperliquid_core::utils::{Address, hex};
    use wasm_bindgen::prelude::{JsError, wasm_bindgen};
    use zeroize::Zeroizing;

    const NETWORK: Network = Network::Testnet;
    /// What every agent this page approves is called, so `extraAgents` lists it.
    const AGENT_NAME: &str = "quantum";
    /// An ECDSA signature, `r`, `s` and `v`.
    const ECDSA_BYTES: u32 = 65;

    fn address(text: &str) -> Result<Address, JsError> {
        text.parse::<Address>().map_err(|error| JsError::new(&error.to_string()))
    }

    fn amount(text: &str) -> Result<Amount, JsError> {
        Amount::parse(text).map_err(|error| JsError::new(&error.to_string()))
    }

    /// Milliseconds from the page, where they are a JavaScript number.
    fn nonce(ms: f64) -> u64 {
        ms as u64
    }

    fn random_bytes<const N: usize>() -> Result<Zeroizing<[u8; N]>, JsError> {
        let mut bytes = Zeroizing::new([0_u8; N]);
        getrandom02::getrandom(bytes.as_mut_slice()).map_err(|error| JsError::new(&error.to_string()))?;
        Ok(bytes)
    }

    /// A new ECDSA secret key, as hex.
    #[wasm_bindgen(js_name = newKey)]
    pub fn new_key() -> Result<String, JsError> {
        let secret = random_bytes::<32>()?;
        LocalKey::from_bytes(&secret)?;
        Ok(hex::encode_prefixed(secret.as_slice()))
    }

    /// The address of an ECDSA secret key given as hex.
    #[wasm_bindgen(js_name = addressOf)]
    pub fn address_of(secret: &str) -> Result<String, JsError> {
        Ok(LocalKey::from_hex(secret)?.address().to_hex())
    }

    /// The user-signed actions the wallet signs, by name.
    enum Wallet {
        Agent(ApproveAgent),
        Fund(SpotSend),
        Move(SendAsset),
        Withdraw(Withdraw3),
    }

    impl Wallet {
        fn of(kind: &str, target: &str, value: &str, at: f64) -> Result<Wallet, JsError> {
            let at = nonce(at);
            Ok(match kind {
                "agent" => Wallet::Agent(ApproveAgent::new(address(target)?, AGENT_NAME, at)),
                "fund" => Wallet::Fund(SpotSend::new(address(target)?, NETWORK.usdc().wire, amount(value)?, at)),
                "move" => Wallet::Move(spot_to_perp(address(target)?, value, at)?),
                "withdraw" => Wallet::Withdraw(Withdraw3::new(address(target)?, amount(value)?, at)),
                other => return Err(JsError::new(&format!("no wallet action {other}"))),
            })
        }

        fn action(&self) -> &dyn UserActionRef {
            match self {
                Wallet::Agent(action) => action,
                Wallet::Fund(action) => action,
                Wallet::Move(action) => action,
                Wallet::Withdraw(action) => action,
            }
        }
    }

    /// What the page needs of a user-signed action, behind one reference.
    trait UserActionRef {
        fn wallet_json(&self) -> String;
        fn body(&self, signature: &Signature) -> String;
    }

    impl<A: UserAction> UserActionRef for A {
        fn wallet_json(&self) -> String {
            UserAction::wallet_json(self, NETWORK)
        }

        fn body(&self, signature: &Signature) -> String {
            UserAction::body(self, signature, NETWORK)
        }
    }

    /// `amount` USDC from `user`'s spot balance to its perp balance.
    fn spot_to_perp(user: Address, value: &str, at: u64) -> Result<SendAsset, JsError> {
        Ok(SendAsset::new(user, "spot", "", NETWORK.usdc().wire, amount(value)?, at))
    }

    /// The typed data a wallet signs (`eth_signTypedData_v4`) for one action: `agent` approves the
    /// agent at `target`, `fund` sends `value` spot USDC to `target`, `move` moves `value` USDC from spot
    /// to perp for `target`, and `withdraw` withdraws `value` USDC to `target`.
    #[wasm_bindgen(js_name = walletTypedData)]
    pub fn wallet_typed_data(kind: &str, target: &str, value: &str, at: f64) -> Result<String, JsError> {
        Ok(Wallet::of(kind, target, value, at)?.action().wallet_json())
    }

    /// The `/exchange` body for the same action, with the wallet's signature.
    #[wasm_bindgen(js_name = walletBody)]
    pub fn wallet_body(kind: &str, target: &str, value: &str, at: f64, signature: &str) -> Result<String, JsError> {
        let signature = Signature::from_hex(signature)?;
        Ok(Wallet::of(kind, target, value, at)?.action().body(&signature))
    }

    /// `value` USDC between `master`'s spot and perp balances, signed by the agent whose secret key is
    /// `agent`: `direction` is `perp` (spot to perp) or `spot` (perp to spot). With `core` the body is
    /// for `/core`, acting for `master`, else for `/exchange`. The agent signs with ECDSA alone:
    /// Hyperliquid takes no SLH-DSA key for an agent yet.
    #[wasm_bindgen(js_name = agentMove)]
    pub fn agent_move(
        agent: &str,
        master: &str,
        direction: &str,
        value: &str,
        at: f64,
        core: bool,
    ) -> Result<Signed, JsError> {
        let (from, to) = match direction {
            "perp" => ("spot", ""),
            "spot" => ("", "spot"),
            other => return Err(JsError::new(&format!("no direction {other}"))),
        };
        let master = address(master)?;
        let at = nonce(at);
        let action = AgentSendAsset::new(master, from, to, NETWORK.usdc().wire, amount(value)?, at);
        let key = LocalKey::from_hex(agent)?;
        let body = if core {
            CoreSigner::new(key, None).acting_for(ActsFor::Master(master)).sign_action(NETWORK, &action, at, None)?
        } else {
            let signature = key.sign_digest(&action.digest(at, None, NETWORK))?;
            action.body(at, &signature, None)
        };
        Ok(Signed { body, signature_bytes: ECDSA_BYTES })
    }

    /// A signed `/core` request: its body and the bytes of signature it carries.
    #[wasm_bindgen(getter_with_clone)]
    pub struct Signed {
        pub body: String,
        #[wasm_bindgen(js_name = signatureBytes)]
        pub signature_bytes: u32,
    }

    /// The post-quantum account: an ECDSA key and an SLH-DSA key, both made in the page.
    #[wasm_bindgen]
    pub struct PqAccount {
        ecdsa: Zeroizing<[u8; 32]>,
        slh: Zeroizing<[u8; SLH_SECRET_KEY_LEN]>,
        /// Whether the venue holds the SLH-DSA key for the address, so every action needs it.
        key_set: bool,
    }

    #[wasm_bindgen]
    impl PqAccount {
        /// New keys.
        pub fn create() -> Result<PqAccount, JsError> {
            let ecdsa = random_bytes::<32>()?;
            LocalKey::from_bytes(&ecdsa)?;
            let slh = SlhKey::generate()?.to_bytes();
            Ok(PqAccount { ecdsa, slh, key_set: false })
        }

        /// Keys saved before, as hex.
        pub fn restore(ecdsa: &str, slh: &str) -> Result<PqAccount, JsError> {
            let mut ecdsa_bytes = Zeroizing::new([0_u8; 32]);
            ecdsa_bytes.copy_from_slice(&hex::decode_array::<32>(ecdsa)?);
            LocalKey::from_bytes(&ecdsa_bytes)?;
            let mut slh_bytes = Zeroizing::new([0_u8; SLH_SECRET_KEY_LEN]);
            slh_bytes.copy_from_slice(&hex::decode_array::<SLH_SECRET_KEY_LEN>(slh)?);
            SlhKey::from_bytes(&slh_bytes)?;
            Ok(PqAccount { ecdsa: ecdsa_bytes, slh: slh_bytes, key_set: false })
        }

        #[wasm_bindgen(js_name = ecdsaSecret)]
        pub fn ecdsa_secret(&self) -> String {
            hex::encode_prefixed(self.ecdsa.as_slice())
        }

        #[wasm_bindgen(js_name = slhSecret)]
        pub fn slh_secret(&self) -> String {
            hex::encode_prefixed(self.slh.as_slice())
        }

        pub fn address(&self) -> Result<String, JsError> {
            Ok(LocalKey::from_bytes(&self.ecdsa)?.address().to_hex())
        }

        #[wasm_bindgen(js_name = slhPublicKey)]
        pub fn slh_public_key(&self) -> Result<String, JsError> {
            Ok(hex::encode_prefixed(&SlhKey::from_bytes(&self.slh)?.public_key()))
        }

        /// Says whether the venue holds the SLH-DSA key, from `userAuthState`.
        #[wasm_bindgen(js_name = setKeySet)]
        pub fn set_key_set(&mut self, set: bool) {
            self.key_set = set;
        }

        fn signer(&self, with_slh: bool) -> Result<CoreSigner, JsError> {
            let slh = if with_slh { Some(SlhKey::from_bytes(&self.slh)?) } else { None };
            Ok(CoreSigner::new(LocalKey::from_bytes(&self.ecdsa)?, slh))
        }

        fn bytes(&self, proofs: u32) -> u32 {
            let slh = SLH_SIGNATURE_LEN as u32;
            ECDSA_BYTES + if self.key_set { slh } else { 0 } + proofs * slh
        }

        /// `setAuthState` setting the SLH-DSA key: the key's proof inside, and the request signed by
        /// the ECDSA key alone, as no key is set yet.
        #[wasm_bindgen(js_name = setKey)]
        pub fn set_key(&self, at: f64) -> Result<Signed, JsError> {
            let signer = self.signer(self.key_set)?;
            let action = signer.set_key_action(NETWORK, &SlhKey::from_bytes(&self.slh)?)?;
            let body = signer.sign_auth_state(NETWORK, &action, nonce(at), None)?;
            Ok(Signed { body, signature_bytes: self.bytes(1) })
        }

        /// `setAuthState` clearing the key, signed by it.
        #[wasm_bindgen(js_name = clearKey)]
        pub fn clear_key(&self, at: f64) -> Result<Signed, JsError> {
            let signer = self.signer(true)?;
            let action = df_hyperliquid_core::account::SetAuthState::clear();
            let body = signer.sign_auth_state(NETWORK, &action, nonce(at), None)?;
            Ok(Signed { body, signature_bytes: ECDSA_BYTES + SLH_SIGNATURE_LEN as u32 })
        }

        /// A user-signed action (`agent`, `move` or `withdraw`, as [`wallet_typed_data`] takes them)
        /// signed for `/core`.
        pub fn sign(&self, kind: &str, target: &str, value: &str, at: f64) -> Result<Signed, JsError> {
            let signer = self.signer(self.key_set)?;
            let body = match Wallet::of(kind, target, value, at)? {
                Wallet::Agent(action) => signer.sign_user_action(NETWORK, &action, None)?,
                Wallet::Fund(action) => signer.sign_user_action(NETWORK, &action, None)?,
                Wallet::Move(action) => signer.sign_user_action(NETWORK, &action, None)?,
                Wallet::Withdraw(action) => signer.sign_user_action(NETWORK, &action, None)?,
            };
            Ok(Signed { body, signature_bytes: self.bytes(0) })
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    println!("quantum-safe-demo is a wasm example: build it with --target wasm32-unknown-unknown");
}
