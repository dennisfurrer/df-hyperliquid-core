//! HTTP and websocket for the browser and Workers: [`Web`] sends requests
//! through the global `fetch`, [`clock`] is `Date.now()`, and a [`Feed`] keeps
//! the websocket open over the global `WebSocket`. Hand the first two to a
//! [`crate::Client`]:
//!
//! ```ignore
//! use df_hyperliquid_core::client::web::{Web, clock};
//! use df_hyperliquid_core::{Client, Network};
//!
//! let client = Client::reader(Web, Network::Mainnet, clock);
//! ```
//!
//! and a [`crate::live::Session`] to the feed, then read the
//! [`crate::live::Event`]s it hands back:
//!
//! ```ignore
//! use df_hyperliquid_core::Network;
//! use df_hyperliquid_core::client::web::Feed;
//! use df_hyperliquid_core::live::{Session, Subscription};
//!
//! let mut feed = Feed::start(Session::new(Network::Mainnet));
//! feed.subscribe(Subscription::AllMids { dex: String::new() }).await?;
//! while let Some(event) = feed.next().await {
//!     // Opened, Frame, Unreadable, or Closed with the delay before the next dial.
//! }
//! ```
//!
//! `fetch`, `WebSocket` and `setTimeout` are read off the global object, so
//! this runs in a page, a Web Worker, a Cloudflare Worker and Node 22. The API
//! answers CORS with `*`. Requests are never retried.

pub mod socket;

use crate::client::{Http, Method, Request, Response, TransportError};
use js_sys::{Array, Function, Promise, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Headers, RequestInit};

pub use socket::Feed;

/// How long a request may take, connection and answer together, in milliseconds.
pub const TIMEOUT_MS: u32 = 30_000;

/// The global `fetch`. A request gives up after [`TIMEOUT_MS`], in a runtime with `AbortSignal.timeout`
/// (browsers since 2022, Node, Workers), and follows no redirect, so a signed body goes to one address.
#[derive(Debug, Clone, Copy, Default)]
pub struct Web;

impl Http for Web {
    async fn send(&self, request: Request) -> Result<Response, TransportError> {
        request.refuse_if_offline()?;
        let global = js_sys::global();
        let fetch: Function =
            Reflect::get(&global, &JsValue::from_str("fetch")).map_err(unreachable)?.dyn_into().map_err(unreachable)?;
        let headers = Headers::new().map_err(unreachable)?;
        for (name, value) in &request.headers {
            headers.append(name, value).map_err(unreachable)?;
        }
        let init = RequestInit::new();
        init.set_method(match request.method {
            Method::Get => "GET",
            Method::Post => "POST",
        });
        init.set_headers(&headers);
        if !request.body.is_empty() {
            init.set_body(&Uint8Array::from(request.body.as_slice()));
        }
        if let Some(signal) = deadline(&global) {
            Reflect::set(&init, &JsValue::from_str("signal"), &signal).map_err(unreachable)?;
        }
        // The one word besides `follow` that Workers take too.
        Reflect::set(&init, &JsValue::from_str("redirect"), &JsValue::from_str("manual")).map_err(unreachable)?;
        let promise: Promise = fetch
            .call2(&global, &JsValue::from_str(&request.url), &init)
            .map_err(unreachable)?
            .dyn_into()
            .map_err(unreachable)?;
        let answer: web_sys::Response =
            JsFuture::from(promise).await.map_err(unreachable)?.dyn_into().map_err(unreachable)?;
        let status = answer.status();
        // A page gets a redirect with its status and headers taken out; Node and Workers give it whole.
        if status == 0 {
            return Err(TransportError::Unreachable("the answer was a redirect, and none is followed".to_owned()));
        }
        let headers = headers_of(&answer.headers());
        let buffer = JsFuture::from(answer.array_buffer().map_err(unreachable)?).await.map_err(unreachable)?;
        Ok(Response { status, headers, body: Uint8Array::new(&buffer).to_vec() })
    }
}

/// A signal that ends the request after [`TIMEOUT_MS`]; `None` where the runtime has none.
fn deadline(global: &JsValue) -> Option<JsValue> {
    let signals = Reflect::get(global, &JsValue::from_str("AbortSignal")).ok()?;
    let timeout: Function = Reflect::get(&signals, &JsValue::from_str("timeout")).ok()?.dyn_into().ok()?;
    timeout.call1(&signals, &JsValue::from(TIMEOUT_MS)).ok()
}

/// Every header as a name and a value. Fetch gives names in lower case.
fn headers_of(headers: &Headers) -> Vec<(String, String)> {
    let Ok(Some(entries)) = js_sys::try_iter(headers) else { return Vec::new() };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let pair: Array = entry.dyn_into().ok()?;
            Some((pair.get(0).as_string()?, pair.get(1).as_string()?))
        })
        .collect()
}

/// No answer: fetch refused before the venue said anything. For `/exchange`
/// that means unknown, never failed.
fn unreachable(error: JsValue) -> TransportError {
    let message = Reflect::get(&error, &JsValue::from_str("message")).ok().and_then(|message| message.as_string());
    TransportError::Unreachable(message.unwrap_or_else(|| "the request did not complete".to_owned()))
}

/// Unix milliseconds from `Date.now()`: the [`crate::client::Clock`] in the
/// browser and Workers, where std has no clock.
#[must_use]
pub fn clock() -> u64 {
    // Whole milliseconds below 2^53, so the cast is exact.
    js_sys::Date::now() as u64
}

#[cfg(test)]
#[cfg(target_arch = "wasm32")]
#[path = "tests/fetch.rs"]
mod tests;
