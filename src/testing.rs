//! Helpers for the tests of your own application.
//!
//! [`sign`] gives the `webhook-signature` header for a body, so a test can post a signed
//! webhook to your route:
//!
//! ```
//! use teneo_laravel::testing::sign;
//!
//! let body = r#"{"id":"bat_1","events":[]}"#;
//! let signature = sign("whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw", "bat_1", 1_614_265_330, body);
//! assert!(signature.starts_with("v1,"));
//! // Send `webhook-id`, `webhook-timestamp` and `webhook-signature` with the body.
//! ```

use crate::signature;

/// The `webhook-signature` value for a body, the way Teneo signs it: `v1,` and the base64
/// HMAC-SHA256 of `<id>.<timestamp>.<body>`.
///
/// `secret` is the endpoint's secret as the console shows it, `id` the `webhook-id` header,
/// and `timestamp` the `webhook-timestamp` header in unix seconds. To make a delivery that
/// the endpoint accepts, use the current time as the timestamp.
///
/// # Panics
///
/// Panics when `secret` is not a signing secret.
#[must_use]
pub fn sign(secret: &str, id: &str, timestamp: i64, body: &str) -> String {
    signature::sign(secret, id, &timestamp.to_string(), body.as_bytes())
        .expect("the secret is not a signing secret")
}
