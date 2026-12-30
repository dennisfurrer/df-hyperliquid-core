//! Connecting to Hyperliquid: the [`Client`] that reads, signs and sends over one network's
//! rate-limited `/info` and `/exchange` ([`http`]), the networks, HyperEVM ([`evm`]), the L1
//! [`explorer`], the venue's clock ([`status`]), the native and browser wires and websockets, gRPC
//! streams on native targets and in Cloudflare Workers, and which peers a node sends its data to first
//! ([`gossip`]).

#[cfg(feature = "slh")]
mod core;
pub mod evm;
pub mod explorer;
pub mod gossip;
pub mod http;
#[cfg(feature = "native")]
pub mod native;
pub mod network;
#[cfg(feature = "sign")]
mod send;
pub mod status;
#[cfg(feature = "web")]
pub mod web;
#[cfg(feature = "workers")]
pub mod workers;

use crate::account::SignError;
use crate::client::http::Api;
use crate::client::http::INFO;
use crate::utils::{Address, NonceClock};
use std::sync::{Mutex, PoisonError};

pub use http::{
    Accepted, ApiError, ExchangeResponse, Http, Method, OFFLINE, Request, Response, Spent, Status, Transport,
    TransportError, core, exchange, info, info_request, user_request,
};
pub use network::{
    L1_CHAIN_ID, MAINNET_HYPE, MAINNET_USDC, Network, TESTNET_HYPE, TESTNET_USDC, Token, USDC_INDEX, UnknownNetwork,
};

/// Unix milliseconds. Injected: std has no clock in the browser or Workers,
/// and a test pins the time.
pub type Clock = fn() -> u64;

/// Why an action was not taken. An action whose answer never came
/// ([`TransportError::Unreachable`]) may have landed, so it is never resent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SendError {
    /// Signing failed, or the signature did not recover to the signer. Nothing was sent.
    #[error(transparent)]
    Sign(#[from] SignError),
    /// The post to `/exchange` failed or the venue refused the action.
    #[error(transparent)]
    Api(#[from] ApiError),
}

impl SendError {
    /// Whether the action may have landed all the same: no answer came, a gateway answered for the
    /// venue, or the answer did not read. Then read the account before sending anything like it again.
    /// `false` when the venue refused it or it never went out.
    #[must_use]
    pub const fn may_have_landed(&self) -> bool {
        match self {
            SendError::Sign(_) => false,
            SendError::Api(error) => error.may_have_landed(),
        }
    }
}

/// Reads for any module (`markets::perps::meta(&client)`) and, with a
/// [`Signer`](crate::account::Signer), actions. `S` is `()` for a client that only reads.
pub struct Client<H, S = ()> {
    api: Api<H>,
    signer: S,
    vault: Option<Address>,
    /// How long after it is signed an L1 action may still execute, milliseconds.
    lifetime: Option<u64>,
    clock: Clock,
    nonces: Mutex<NonceClock>,
}

/// Its network and the vault it acts for; never its signer or its transport.
impl<H: Http, S> std::fmt::Debug for Client<H, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").field("network", &self.network()).field("vault", &self.vault).finish_non_exhaustive()
    }
}

impl<H: Http> Client<H> {
    /// A client that reads and never signs.
    pub fn reader(http: H, network: Network, clock: Clock) -> Self {
        Client::new(http, network, clock, ())
    }
}

impl<H: Http, S> Client<H, S> {
    /// One network, through `http`, signing with `signer`: the account's own
    /// key or wallet, or an agent for the actions an agent may sign.
    pub fn new(http: H, network: Network, clock: Clock, signer: S) -> Self {
        Client {
            api: Api::new(http, network, clock),
            signer,
            vault: None,
            lifetime: None,
            clock,
            nonces: Mutex::new(NonceClock::new()),
        }
    }

    /// Acts for a subaccount or vault: its L1 actions name it as
    /// `vaultAddress`, and are still signed by this client's signer.
    #[must_use]
    pub fn acting_for(mut self, vault: Address) -> Self {
        self.vault = Some(vault);
        self
    }

    /// The venue refuses each L1 action this client signs alone once `ms` milliseconds have passed since it
    /// was signed (`expiresAfter`), so an order held up on the way cannot execute late. The time is
    /// this client's clock against the venue's block time: leave room for the clock's error and the
    /// way there, a few seconds. An action refused for its expiry counts as five requests against the
    /// address's limit. [`Client::send_expiring`] sets one action's own. User-signed actions
    /// ([`Client::send_user`]) take no expiry, and a multi-sig takes none from here, since each of its
    /// signers signs the expiry too: [`Client::send_multi_sig_expiring`].
    #[must_use]
    pub fn expiring_after(mut self, ms: u64) -> Self {
        self.lifetime = Some(ms);
        self
    }

    /// Sends every read to `url` instead of the network's `/info`: a node provider that serves the
    /// same protocol, such as Dwellir ([`crate::dwellir::info_url`]). Actions still go to the
    /// network's `/exchange`. Reads there pass a rate-limit gate of their own, which counts the
    /// venue's weights ([`Client::info_spent`]); the provider's own limits may differ. So a provider
    /// that refuses a read holds back no action.
    ///
    /// ```no_run
    /// use df_hyperliquid_core::client::native::{Native, clock};
    /// use df_hyperliquid_core::{Client, Network, dwellir};
    ///
    /// let key = std::env::var("DWELLIR_API_KEY").unwrap_or_default();
    /// let client = Client::reader(Native::new(), Network::Mainnet, clock).with_info_url(dwellir::info_url(&key));
    /// ```
    #[must_use]
    pub fn with_info_url(mut self, url: impl Into<String>) -> Self {
        self.api.set_info_url(url.into());
        self
    }

    /// Where reads are sent: the URL given to [`Client::with_info_url`], else the network's
    /// `/info`. It may hold an API key; do not print it.
    #[must_use]
    pub fn info_url(&self) -> String {
        self.api.info_url()
    }

    /// The network every request goes to.
    #[must_use]
    pub const fn network(&self) -> Network {
        self.api.network()
    }

    /// The wire requests are sent through.
    #[must_use]
    pub const fn http(&self) -> &H {
        self.api.http()
    }

    /// The signer actions are signed with; `()` for a reader.
    #[must_use]
    pub const fn signer(&self) -> &S {
        &self.signer
    }

    /// What went out to the venue over the last minute, and whether the gate is closed.
    pub fn spent(&self) -> Spent {
        self.api.spent()
    }

    /// What went out over the last minute to the URL given to [`Client::with_info_url`], and whether
    /// its gate is closed; `None` when reads go to the network.
    pub fn info_spent(&self) -> Option<Spent> {
        self.api.info_spent()
    }

    /// Opens, or refreshes, the connection actions travel on, with one of the venue's lightest
    /// reads (`exchangeStatus`, weight 2), counted like any other. It goes to the network itself,
    /// wherever [`Client::with_info_url`] sends reads. Nothing is signed and the
    /// answer is dropped: a program warms before its first order so that order skips DNS and
    /// the TLS handshake, and [`native::keep_warm`] repeats it between orders.
    pub async fn warm(&self) {
        let _ = self.api.post_to_network(INFO, status::exchange_status_request()).await;
    }

    /// The next nonce: the clock, or one past the last if the clock has not
    /// moved. Each client keeps its own, so give every signer one client.
    pub fn next_nonce(&self) -> u64 {
        self.nonces.lock().unwrap_or_else(PoisonError::into_inner).next((self.clock)())
    }
}

impl<H: Http, S> Transport for Client<H, S> {
    fn post(&self, path: &str, body: String) -> impl Future<Output = Result<String, TransportError>> {
        self.api.post(path, body)
    }
}
