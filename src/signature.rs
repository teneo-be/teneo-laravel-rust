//! Standard Webhooks verification, and the reasons a delivery is refused.

use std::fmt;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

/// The header with the id of the delivery.
pub const ID_HEADER: &str = "webhook-id";
/// The header with the unix time, in seconds, of the attempt.
pub const TIMESTAMP_HEADER: &str = "webhook-timestamp";
/// The header with one or more space-separated `v1,<base64>` signatures.
pub const SIGNATURE_HEADER: &str = "webhook-signature";

const SECRET_PREFIX: &str = "whsec_";

/// The fewest bytes a signing secret may decode to, the minimum of Standard Webhooks.
const MIN_KEY_BYTES: usize = 24;

/// Why a delivery was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refusal {
    /// A required header is missing or empty. Holds the header's name.
    MissingHeader(&'static str),
    /// `webhook-timestamp` is not a number of seconds.
    MalformedTimestamp,
    /// `webhook-signature` holds no `v1,<base64>` signature.
    MalformedSignature,
    /// The timestamp is further from the current time than the tolerance, in either direction.
    TimestampOutOfTolerance,
    /// No signature in the header matches the body.
    SignatureMismatch,
    /// The configured secret cannot be used as a key: it is not `whsec_` and base64 text, or it
    /// decodes to fewer than 24 bytes.
    BadSecret,
    /// The signature is good, but the body is not a JSON object with an `events` array.
    BadBody,
}

impl Refusal {
    /// A short, stable code for the reason, such as `signature_mismatch`.
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        match self {
            Self::MissingHeader(_) => "missing_header",
            Self::MalformedTimestamp => "malformed_timestamp",
            Self::MalformedSignature => "malformed_signature",
            Self::TimestampOutOfTolerance => "timestamp_out_of_tolerance",
            Self::SignatureMismatch => "signature_mismatch",
            Self::BadSecret => "bad_secret",
            Self::BadBody => "bad_body",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHeader(name) => write!(f, "the `{name}` header is missing"),
            Self::MalformedTimestamp => f.write_str("`webhook-timestamp` is not a unix time"),
            Self::MalformedSignature => f.write_str("`webhook-signature` holds no `v1,` signature"),
            Self::TimestampOutOfTolerance => f.write_str("the timestamp is outside the tolerance"),
            Self::SignatureMismatch => f.write_str("no signature matches the body"),
            Self::BadSecret => f.write_str("the signing secret cannot be used"),
            Self::BadBody => f.write_str("the body is not a JSON object with an `events` array"),
        }
    }
}

impl std::error::Error for Refusal {}

/// Verifies a delivery against the current time.
///
/// `id`, `timestamp` and `signature` are the values of the `webhook-id`, `webhook-timestamp` and
/// `webhook-signature` headers, `""` for a header that is missing. `secret` is the endpoint's
/// secret as the console shows it (`whsec_` and base64 text), and it must decode to at least 24
/// bytes. `tolerance` is how far the timestamp may be from now, in either direction. Pass the
/// raw body exactly as it arrived.
///
/// # Errors
///
/// Returns the [`Refusal`] that says why the delivery is not genuine.
pub fn verify(
    id: &str,
    timestamp: &str,
    signature: &str,
    body: &[u8],
    secret: &str,
    tolerance: Duration,
) -> Result<(), Refusal> {
    verify_at(id, timestamp, signature, body, secret, tolerance, now())
}

/// Verifies a delivery against `at`, in unix seconds, instead of the clock.
///
/// It is for tests and for replaying a recorded request. Production code uses [`verify`].
///
/// # Errors
///
/// Returns the [`Refusal`] that says why the delivery is not genuine.
pub fn verify_at(
    id: &str,
    timestamp: &str,
    signature: &str,
    body: &[u8],
    secret: &str,
    tolerance: Duration,
    at: i64,
) -> Result<(), Refusal> {
    let key = key(secret)?;
    let id = header(id, ID_HEADER)?;
    let timestamp = header(timestamp, TIMESTAMP_HEADER)?;
    let signatures = header(signature, SIGNATURE_HEADER)?;

    let seconds: i64 = timestamp.parse().map_err(|_| Refusal::MalformedTimestamp)?;
    if at.abs_diff(seconds) > tolerance.as_secs() {
        return Err(Refusal::TimestampOutOfTolerance);
    }

    let mut candidates = signatures
        .split_ascii_whitespace()
        .filter_map(|part| part.strip_prefix("v1,"))
        .peekable();
    if candidates.peek().is_none() {
        return Err(Refusal::MalformedSignature);
    }

    for candidate in candidates {
        let Ok(decoded) = STANDARD.decode(candidate) else {
            continue;
        };
        // `verify_slice` compares in constant time.
        if mac(&key, id, timestamp, body)?
            .verify_slice(&decoded)
            .is_ok()
        {
            return Ok(());
        }
    }

    Err(Refusal::SignatureMismatch)
}

/// The `webhook-signature` value for a body: `v1,` and the base64 HMAC-SHA256.
pub(crate) fn sign(
    secret: &str,
    id: &str,
    timestamp: &str,
    body: &[u8],
) -> Result<String, Refusal> {
    let key = key(secret)?;
    let mac = mac(&key, id, timestamp, body)?;

    Ok(format!(
        "v1,{}",
        STANDARD.encode(mac.finalize().into_bytes())
    ))
}

fn mac(key: &[u8], id: &str, timestamp: &str, body: &[u8]) -> Result<Hmac<Sha256>, Refusal> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).map_err(|_| Refusal::BadSecret)?;
    mac.update(id.as_bytes());
    mac.update(b".");
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(body);

    Ok(mac)
}

/// The key of a secret: the base64-decoded part after `whsec_`.
fn key(secret: &str) -> Result<Vec<u8>, Refusal> {
    let encoded = secret.trim();
    let encoded = encoded.strip_prefix(SECRET_PREFIX).unwrap_or(encoded);
    match STANDARD.decode(encoded) {
        Ok(key) if key.len() >= MIN_KEY_BYTES => Ok(key),
        _ => Err(Refusal::BadSecret),
    }
}

fn header<'a>(value: &'a str, name: &'static str) -> Result<&'a str, Refusal> {
    Some(value.trim())
        .filter(|value| !value.is_empty())
        .ok_or(Refusal::MissingHeader(name))
}

#[allow(clippy::cast_possible_wrap)]
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}
