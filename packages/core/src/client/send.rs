//! How a [`Client`] signs and sends an action, once, or gives the signed body to post over a websocket.
//! It needs the `sign` feature. Each signature is recovered and must match the signer before anything is
//! posted, since a wallet can sign as a different account than expected.

use crate::account::{SignError, Signature, Signer};
use crate::client::{Accepted, Client, Http, SendError, exchange};
use crate::utils::sign::{Domain, L1Action, MultiSig, TypedStruct, UserAction};

impl<H: Http, S: Signer> Client<H, S> {
    /// Signs an L1 action at the next nonce and sends it once.
    pub async fn send(&self, action: &(impl L1Action + ?Sized)) -> Result<Accepted, SendError> {
        self.send_at(action, self.next_nonce()).await
    }

    /// Signs an L1 action at `nonce` and sends it once. The nonce must be new
    /// for this signer; [`Client::send`] takes care of that.
    pub async fn send_at(&self, action: &(impl L1Action + ?Sized), nonce: u64) -> Result<Accepted, SendError> {
        let body = self.sign_at(action, nonce, self.expiry()).await?;
        Ok(exchange(&self.api, body).await?)
    }

    /// Signs an L1 action at the next nonce and sends it once; the venue refuses it once
    /// `expires_after` (unix milliseconds) has passed. See [`Client::expiring_after`].
    pub async fn send_expiring(
        &self,
        action: &(impl L1Action + ?Sized),
        expires_after: u64,
    ) -> Result<Accepted, SendError> {
        let body = self.sign_at(action, self.next_nonce(), Some(expires_after)).await?;
        Ok(exchange(&self.api, body).await?)
    }

    /// Signs a user-signed action under this network's chain and sends it
    /// once. Its nonce is the one it was built with ([`Client::next_nonce`]
    /// gives one). Only the account's own key may sign these.
    pub async fn send_user(&self, action: &(impl UserAction + ?Sized)) -> Result<Accepted, SendError> {
        Ok(exchange(&self.api, self.sign_user(action).await?).await?)
    }

    /// Signs a multi-sig action as its outer signer at `nonce` and sends it once. `multi` holds the
    /// other signers' signatures, made at the same `nonce`: for a user-signed action, the action's
    /// own. This client's signer must be [`MultiSig::outer_signer`]. An L1 action acts for this
    /// client's vault, if it has one, which every signer signed over too; a user-signed one acts for
    /// none. It carries no expiry, whatever [`Client::expiring_after`] says.
    pub async fn send_multi_sig(&self, multi: &MultiSig, nonce: u64) -> Result<Accepted, SendError> {
        self.multi_sig(multi, nonce, None).await
    }

    /// [`Client::send_multi_sig`] for an L1 action the venue refuses once `expires_after` (unix
    /// milliseconds) has passed. Every signature in `multi` was made with the same expiry
    /// ([`MultiSig::payload_digest_expiring`]).
    pub async fn send_multi_sig_expiring(
        &self,
        multi: &MultiSig,
        nonce: u64,
        expires_after: u64,
    ) -> Result<Accepted, SendError> {
        self.multi_sig(multi, nonce, Some(expires_after)).await
    }

    async fn multi_sig(&self, multi: &MultiSig, nonce: u64, expires_after: Option<u64>) -> Result<Accepted, SendError> {
        let network = self.network();
        let vault = if multi.is_user_signed() { None } else { self.vault };
        let typed = multi.typed_expiring(nonce, vault, expires_after, network);
        let signature = self.signed(&Domain::user_signed(network), &typed).await?;
        Ok(exchange(&self.api, multi.body_expiring(nonce, &signature, vault, expires_after, network)).await?)
    }

    /// Signs an L1 action at the next nonce and gives its `/exchange` body without sending it, to
    /// post over a websocket ([`Post::action`](crate::live::Post::action)). It counts against no
    /// limit here. Send it once: the venue takes a nonce once, and a body that got no answer may
    /// have landed.
    ///
    /// ```no_run
    /// use df_hyperliquid_core::account::LocalKey;
    /// use df_hyperliquid_core::client::native::{Feed, Native, clock};
    /// use df_hyperliquid_core::live::{Post, Session};
    /// use df_hyperliquid_core::trade::{Asset, Cancel};
    /// use df_hyperliquid_core::{Client, Network};
    ///
    /// # async fn run(key: LocalKey) -> Result<(), Box<dyn std::error::Error>> {
    /// let client = Client::new(Native::new(), Network::Mainnet, clock, key).expiring_after(5_000);
    /// let feed = Feed::start(Session::new(Network::Mainnet));
    /// let body = client.sign(&Cancel::one(Asset::from_id(0), 91_490_942).fast()).await?;
    /// let id = feed.post(Post::action(&body)?).await?;
    /// # let _ = id;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn sign(&self, action: &(impl L1Action + ?Sized)) -> Result<String, SignError> {
        self.sign_at(action, self.next_nonce(), self.expiry()).await
    }

    /// [`Client::sign`] at `nonce`, with `expires_after` (unix milliseconds) or none, whatever
    /// [`Client::expiring_after`] says.
    pub async fn sign_at(
        &self,
        action: &(impl L1Action + ?Sized),
        nonce: u64,
        expires_after: Option<u64>,
    ) -> Result<String, SignError> {
        let typed = action.typed_expiring(nonce, self.vault, expires_after, self.network());
        let signature = self.signed(&Domain::EXCHANGE, &typed).await?;
        Ok(action.body_expiring(nonce, &signature, self.vault, expires_after))
    }

    /// Signs a user-signed action and gives its `/exchange` body without sending it, as
    /// [`Client::sign`] does an L1 action's.
    pub async fn sign_user(&self, action: &(impl UserAction + ?Sized)) -> Result<String, SignError> {
        let network = self.network();
        let signature = self.signed(&Domain::user_signed(network), &action.typed(network)).await?;
        Ok(action.body(&signature, network))
    }

    /// When an action signed now expires, if this client sets a time.
    pub(super) fn expiry(&self) -> Option<u64> {
        self.lifetime.map(|ms| (self.clock)().saturating_add(ms))
    }

    /// This client's signature over `data`, checked ([`Client::check`]).
    async fn signed(&self, domain: &Domain, data: &TypedStruct<'_>) -> Result<Signature, SignError> {
        let signature = self.signer.sign_typed(domain, data).await?;
        self.check(domain, data, &signature)?;
        Ok(signature)
    }

    /// The signature must recover to the signer before it is posted. A signer whose signatures are
    /// known good ([`Signer::signature_is_known_good`], a [`crate::account::LocalKey`]) is not
    /// recovered in a release build: it signed with the key its address comes from.
    fn check(&self, domain: &Domain, data: &TypedStruct<'_>, signature: &Signature) -> Result<(), SignError> {
        if !recovers(self.signer.signature_is_known_good(), cfg!(debug_assertions)) {
            return Ok(());
        }
        crate::account::verify(&data.digest(domain), signature, self.signer.address())
    }
}

/// Whether [`Client`] recovers a signature before posting it: always in a debug build, and in a
/// release build only when the signer does not vouch for it ([`Signer::signature_is_known_good`]).
const fn recovers(known_good: bool, debug_build: bool) -> bool {
    !known_good || debug_build
}

#[cfg(test)]
#[path = "tests/check.rs"]
mod tests;
