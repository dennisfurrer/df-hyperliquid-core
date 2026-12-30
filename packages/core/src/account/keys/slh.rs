//! An SLH-DSA-SHA2-128s key (FIPS 205), the second key an address may set for `/core`: a signature
//! scheme meant to hold against quantum computers. Needs the `slh` feature.
//!
//! Signing is slow and the signature is large: about 70 ms on an Apple M5 Max in a release build,
//! for 7,856 bytes. Sign away from a thread that must answer quickly, such as with
//! `tokio::task::spawn_blocking`.
//!
//! Back the key up before setting it: once an address has set a key, every action it signs needs
//! that key, including the one that clears it. An address whose key is lost can no longer act.

use slh_dsa::signature::rand_core::{TryCryptoRng, TryRng};
use slh_dsa::{Sha2_128s, SigningKey};
use zeroize::Zeroizing;

use crate::account::SignError;
use crate::client::network::Network;
use crate::utils::address::Address;
use crate::utils::sign::core::{SLH_CONTEXT, SLH_PUBLIC_KEY_LEN, SLH_SIGNATURE_LEN, SlhAuth, evm_message, key_message};

/// An SLH-DSA secret key in bytes: `SK.seed || SK.prf || PK.seed || PK.root`, as FIPS 205 and
/// OpenSSL's raw private key write it.
pub const SLH_SECRET_KEY_LEN: usize = 64;

/// The randomness a hedged signature adds, in bytes.
const OPT_RAND_LEN: usize = 16;

/// An SLH-DSA-SHA2-128s key held in memory, wiped on drop.
pub struct SlhKey(SigningKey<Sha2_128s>);

impl SlhKey {
    /// A new key from the system's random source.
    pub fn generate() -> Result<SlhKey, SignError> {
        let mut source = SystemRandom { failed: false };
        let key = SigningKey::<Sha2_128s>::new(&mut source);
        match source.failed {
            true => Err(SignError::Sign),
            false => Ok(SlhKey(key)),
        }
    }

    /// From the [`SLH_SECRET_KEY_LEN`] bytes of [`SlhKey::to_bytes`]. The public half is taken as it
    /// is: a key whose bytes were damaged signs for another public key, which the venue refuses.
    pub fn from_bytes(secret: &[u8; SLH_SECRET_KEY_LEN]) -> Result<SlhKey, SignError> {
        SigningKey::<Sha2_128s>::try_from(secret.as_slice()).map(SlhKey).map_err(|_| SignError::NotAKey)
    }

    /// The secret key's bytes, to back up; wiped when dropped.
    #[must_use]
    pub fn to_bytes(&self) -> Zeroizing<[u8; SLH_SECRET_KEY_LEN]> {
        let mut out = Zeroizing::new([0_u8; SLH_SECRET_KEY_LEN]);
        out.copy_from_slice(&self.0.to_bytes());
        out
    }

    /// The public key, `PK.seed || PK.root`: what `userAuthState` answers once it is set.
    #[must_use]
    pub fn public_key(&self) -> [u8; SLH_PUBLIC_KEY_LEN] {
        let mut out = [0_u8; SLH_PUBLIC_KEY_LEN];
        out.copy_from_slice(&self.0.as_ref().to_bytes());
        out
    }

    /// Signs `message` with the pure interface of FIPS 205 and the context `Hyperliquid`, hedged:
    /// with 16 fresh random bytes, as FIPS 205 recommends.
    pub fn sign(&self, message: &[u8]) -> Result<SlhAuth, SignError> {
        let mut opt_rand = Zeroizing::new([0_u8; OPT_RAND_LEN]);
        getrandom02::getrandom(opt_rand.as_mut_slice()).map_err(|_| SignError::Sign)?;
        self.signed(message, Some(opt_rand.as_slice()))
    }

    /// [`SlhKey::sign`] in its deterministic variant, `PK.seed` in place of the random bytes: the
    /// same message always gives the same signature. The venue's examples are made this way.
    pub fn sign_deterministic(&self, message: &[u8]) -> Result<SlhAuth, SignError> {
        self.signed(message, None)
    }

    fn signed(&self, message: &[u8], opt_rand: Option<&[u8]>) -> Result<SlhAuth, SignError> {
        let signature = self.0.try_sign_with_context(message, SLH_CONTEXT, opt_rand).map_err(|_| SignError::Sign)?;
        let bytes = signature.to_bytes().to_vec();
        debug_assert_eq!(bytes.len(), SLH_SIGNATURE_LEN);
        Ok(SlhAuth::new(self.public_key(), bytes))
    }

    /// The signature a `setAuthState` action carries to set this key for `signer`, over
    /// [`key_message`].
    pub fn prove_possession(&self, network: Network, signer: Address) -> Result<SlhAuth, SignError> {
        self.sign(&key_message(network, signer))
    }

    /// The `slhAuth` that `eth_sendRawTransaction2` takes beside `raw_transaction`, a HyperEVM
    /// transaction already signed with the address's ECDSA key: a signature over [`evm_message`].
    pub fn sign_evm(&self, raw_transaction: &[u8]) -> Result<SlhAuth, SignError> {
        self.sign(&evm_message(raw_transaction))
    }
}

/// The public key only; never the secret.
impl std::fmt::Debug for SlhKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SlhKey").field(&crate::utils::hex::encode_prefixed(&self.public_key())).finish()
    }
}

/// The system's random source, as the key generator takes one. It cannot report a failure, so it
/// notes one and [`SlhKey::generate`] refuses the key.
struct SystemRandom {
    failed: bool,
}

impl TryRng for SystemRandom {
    type Error = core::convert::Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut bytes = [0_u8; 4];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut bytes = [0_u8; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        if getrandom02::getrandom(dst).is_err() {
            self.failed = true;
        }
        Ok(())
    }
}

impl TryCryptoRng for SystemRandom {}

#[cfg(test)]
#[path = "tests/slh.rs"]
mod tests;
