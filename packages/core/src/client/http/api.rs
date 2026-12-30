//! One network's `/info`, `/exchange` and explorer behind one rate-limit gate, the part of a
//! [`crate::client::Client`] that posts. Every read and send passes the gate and the
//! meter; the [`Http`] underneath knows nothing of networks. Reads sent to another URL, such as a node
//! provider's, pass a gate and a meter of their own: its limits are not the venue's.

use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::client::Clock;
use crate::client::explorer::EXPLORER;
use crate::client::http::limit::{Gate, Meter, Spent, action_weight, base_weight, per_items, read_weight};
use crate::client::http::transport::{CORE, EXCHANGE, Http, INFO, Request, Transport, TransportError};
use crate::client::network::Network;
use crate::utils::json::Json;

/// How the meter names a post to `/exchange` or `/core`.
const EXCHANGE_KIND: &str = "exchange";

#[derive(Debug, Default)]
struct Limiter {
    gate: Gate,
    meter: Meter,
}

/// Where reads go instead of the network's `/info`, such as a node provider's.
struct Provider {
    url: String,
    limiter: Mutex<Limiter>,
}

/// One network's endpoints, rate limited.
pub(crate) struct Api<H> {
    http: H,
    network: Network,
    provider: Option<Provider>,
    clock: Clock,
    limiter: Mutex<Limiter>,
}

impl<H: Http> Api<H> {
    pub(crate) fn new(http: H, network: Network, clock: Clock) -> Self {
        Api { http, network, provider: None, clock, limiter: Mutex::new(Limiter::default()) }
    }

    /// Reads go to `url` instead of the network's `/info`.
    pub(crate) fn set_info_url(&mut self, url: String) {
        self.provider = Some(Provider { url, limiter: Mutex::new(Limiter::default()) });
    }

    /// Where reads go: the URL set with [`Api::set_info_url`], else the network's `/info`.
    pub(crate) fn info_url(&self) -> String {
        match &self.provider {
            Some(provider) => provider.url.clone(),
            None => format!("{}{INFO}", self.network.api_url()),
        }
    }

    #[must_use]
    pub(crate) const fn network(&self) -> Network {
        self.network
    }

    #[must_use]
    pub(crate) const fn http(&self) -> &H {
        &self.http
    }

    /// What went out to the network over the last minute, and how long its gate stays closed.
    pub(crate) fn spent(&self) -> Spent {
        self.spent_of(&self.limiter)
    }

    /// The same of the URL set with [`Api::set_info_url`]; `None` with none set.
    pub(crate) fn info_spent(&self) -> Option<Spent> {
        self.provider.as_ref().map(|provider| self.spent_of(&provider.limiter))
    }

    fn spent_of(&self, limiter: &Mutex<Limiter>) -> Spent {
        let now = (self.clock)();
        let mut limiter = locked(limiter);
        let cooldown_ms = limiter.gate.cooldown_ms(now);
        Spent { cooldown_ms, ..limiter.meter.spent(now) }
    }

    /// [`Transport::post`] to the network itself, wherever reads go.
    pub(crate) async fn post_to_network(&self, path: &str, body: String) -> Result<String, TransportError> {
        let url = match path {
            EXPLORER => self.network.explorer_url().to_owned(),
            _ => format!("{}{path}", self.network.api_url()),
        };
        self.go(&self.limiter, url, path != EXCHANGE && path != CORE, body).await
    }

    /// Past the gate, then to `url`. A read near the limit is held back as
    /// [`TransportError::RateLimited`] without going out; an action never is, but a closed gate holds
    /// both. A request counts from the moment it leaves, answered or not. What a read adds for the items it
    /// lists counts once its answer is here, so many of those sent at once can still pass the limit.
    /// Nothing is retried.
    async fn go(
        &self,
        limiter: &Mutex<Limiter>,
        url: String,
        is_read: bool,
        body: String,
    ) -> Result<String, TransportError> {
        let (kind, base) = match is_read {
            true => {
                let kind = Json::parse(&body)
                    .ok()
                    .and_then(|request| request.get("type").and_then(Json::as_str).map(ToOwned::to_owned))
                    .unwrap_or_default();
                let base = base_weight(&kind);
                (kind, base)
            }
            false => (EXCHANGE_KIND.to_owned(), action_weight(batched(&body))),
        };
        let ticket = {
            let now = (self.clock)();
            let mut limiter = locked(limiter);
            let ticket = limiter.gate.open(now).map_err(|wait| rate_limited(Some(wait)))?;
            if is_read && let Some(wait) = limiter.meter.wait_for(now, base) {
                return Err(rate_limited(Some(wait)));
            }
            limiter.meter.record(now, &kind, base);
            ticket
        };
        let response = self.http.send(Request::post_json(url, body)).await?;
        if response.status == 429 {
            let now = (self.clock)();
            let mut limiter = locked(limiter);
            limiter.meter.refuse(now);
            let wait = limiter.gate.struck(ticket, now, response.retry_after_ms());
            return Err(rate_limited(Some(wait)));
        }
        let text = response.text();
        if !response.is_success() {
            return Err(TransportError::Status { status: response.status, body: text });
        }
        let remaining = response.header("rate-limit-remaining").and_then(|left| left.trim().parse().ok());
        // Counted before the lock is taken: a long answer keeps no other request waiting.
        let extra = match is_read && per_items(&kind).is_some() {
            true => read_weight(&kind, items(&text)).saturating_sub(base),
            false => 0,
        };
        let mut limiter = locked(limiter);
        limiter.meter.remaining = remaining.or(limiter.meter.remaining);
        if extra > 0 {
            limiter.meter.add((self.clock)(), &kind, extra);
        }
        limiter.gate.passed(ticket);
        Ok(text)
    }
}

impl<H: Http> Transport for Api<H> {
    /// To the network's endpoint, or for a read to the URL set with [`Api::set_info_url`].
    async fn post(&self, path: &str, body: String) -> Result<String, TransportError> {
        match &self.provider {
            Some(provider) if path == INFO => self.go(&provider.limiter, provider.url.clone(), true, body).await,
            _ => self.post_to_network(path, body).await,
        }
    }
}

fn locked(limiter: &Mutex<Limiter>) -> MutexGuard<'_, Limiter> {
    limiter.lock().unwrap_or_else(PoisonError::into_inner)
}

const fn rate_limited(retry_after_ms: Option<u64>) -> TransportError {
    TransportError::RateLimited { retry_after_ms }
}

/// The orders, cancels or modifies an `/exchange` body (`action`) or a `/core` body (`a`) batches.
fn batched(body: &str) -> usize {
    let Ok(body) = Json::parse(body) else { return 0 };
    let Some(action) = body.get("action").or_else(|| body.get("a")) else { return 0 };
    ["orders", "cancels", "modifies"]
        .iter()
        .find_map(|key| action.get(key).and_then(Json::as_array))
        .map_or(0, <[Json]>::len)
}

/// How many items an answer lists; 0 for anything that is not a list.
fn items(text: &str) -> usize {
    serde_json::from_str::<Vec<serde::de::IgnoredAny>>(text).map_or(0, |list| list.len())
}

#[cfg(test)]
#[path = "tests/api.rs"]
mod tests;
