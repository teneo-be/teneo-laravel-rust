//! The webhook endpoint: verifies each delivery and dispatches its events.
//!
//! The service provider registers [`handle`] at `POST /teneo/webhook` when `TENEO_WEBHOOK_SECRET`
//! is set. To register it yourself, for example on another path or domain, add the route:
//!
//! ```
//! use laravel::routing::Router;
//!
//! fn routes(route: &mut Router) {
//!     route.post("/hooks/teneo", teneo_laravel::webhooks::handle);
//! }
//! ```
//!
//! Register it without the `web` middleware group, whose CSRF check rejects webhook requests:
//! use `routing.routes(..)` or `routing.api(..)`, not `routing.web(..)`.

use laravel::axum::Json;
use laravel::axum::body::Bytes;
use laravel::axum::http::{HeaderMap, StatusCode};
use laravel::time::ToSpan;
use serde_json::{Value, json};

use crate::events::{Batch, Decoded};
use crate::{ConfigError, Refusal, TeneoConfig, signature};

/// How long a handled event id is remembered: longer than Teneo keeps an event for retries.
const REMEMBER_FOR_DAYS: i64 = 6;

/// Verifies a delivery and dispatches its [events](crate::events).
///
/// Answers `200` with `{"status": "ok"}` once the listeners have run, and `401` with the reason,
/// such as `signature_mismatch`, when the delivery is not genuine. A body that is signed but is
/// not a batch of Teneo events answers `400`. A listener's error answers `500`, so Teneo sends
/// the batch again. So does a missing `TENEO_WEBHOOK_SECRET`.
///
/// With `TENEO_WEBHOOK_DEDUPE` on, the default, an event whose listeners already succeeded is
/// not dispatched again when the batch is retried.
///
/// # Errors
///
/// Fails when `TENEO_WEBHOOK_SECRET` is not set or cannot be used, or a listener fails.
pub async fn handle(headers: HeaderMap, body: Bytes) -> laravel::Result<(StatusCode, Json<Value>)> {
    match verify(&headers, &body) {
        Ok(()) => {}
        Err(Rejected::Config(error)) => return Err(laravel::Error::new(500, error)),
        Err(Rejected::Refused(Refusal::BadSecret)) => {
            return Err(laravel::Error::new(500, ConfigError::InvalidWebhookSecret));
        }
        Err(Rejected::Refused(refusal)) => return Ok(refused(refusal)),
    }

    let batch = match Batch::parse(&body) {
        Ok(batch) => batch,
        Err(refusal) => return Ok(refused(refusal)),
    };

    dispatch(batch).await?;

    Ok((StatusCode::OK, Json(json!({ "status": "ok" }))))
}

/// Verifies a delivery with the configured secret and tolerance.
///
/// Use it in a handler of your own. Pass the raw body exactly as it arrived.
///
/// # Errors
///
/// Fails when the secret is not configured, or the delivery is not genuine.
pub fn verify(headers: &HeaderMap, body: &[u8]) -> Result<(), Rejected> {
    let config = laravel::config();
    let webhooks = &config.section::<TeneoConfig>().webhooks;
    let secret = webhooks
        .secret
        .as_deref()
        .ok_or(ConfigError::MissingWebhookSecret)?;

    Ok(signature::verify(
        secret,
        webhooks.tolerance,
        headers,
        body,
    )?)
}

/// Dispatches the events of a batch, in order.
///
/// Each event dispatches its typed event, then [`EventReceived`](crate::events::EventReceived).
/// With `TENEO_WEBHOOK_DEDUPE` on, an event is skipped when its id is in the cache, and its id is
/// stored only after its listeners succeeded. The first failing listener stops the batch, so the
/// events after it are dispatched on the retry.
///
/// A cache that cannot be read or written never fails the delivery: the event is dispatched, so
/// the worst case is a duplicate, never a lost event.
///
/// # Errors
///
/// Returns the first listener's error.
pub async fn dispatch(batch: Batch) -> laravel::Result<()> {
    let dedupe = laravel::config().section::<TeneoConfig>().webhooks.dedupe;

    for event in batch.events {
        let key = dedupe.then(|| cache_key(&event));
        if let Some(key) = &key
            && laravel::cache::has(key).await.unwrap_or(false)
        {
            continue;
        }

        event.dispatch().await?;

        if let Some(key) = &key {
            let _ = laravel::cache::put(key, true, REMEMBER_FOR_DAYS.days()).await;
        }
    }

    Ok(())
}

fn cache_key(event: &Decoded) -> String {
    format!("teneo:webhook:handled:{}", event.id())
}

fn refused(refusal: Refusal) -> (StatusCode, Json<Value>) {
    let status = match refusal {
        Refusal::BadBody => StatusCode::BAD_REQUEST,
        _ => StatusCode::UNAUTHORIZED,
    };
    let error = match refusal {
        Refusal::BadBody => "Invalid body",
        _ => "Invalid signature",
    };

    (
        status,
        Json(json!({ "error": error, "reason": refusal.reason() })),
    )
}

/// Why [`verify`] rejected a delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Rejected {
    /// The endpoint is not configured. Answer `500`.
    Config(ConfigError),
    /// The delivery is not genuine. Answer `401`.
    Refused(Refusal),
}

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Config(error) => error.fmt(f),
            Self::Refused(refusal) => refusal.fmt(f),
        }
    }
}

impl std::error::Error for Rejected {}

impl From<ConfigError> for Rejected {
    fn from(error: ConfigError) -> Self {
        Self::Config(error)
    }
}

impl From<Refusal> for Rejected {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}
