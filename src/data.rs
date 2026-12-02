//! The typed data of a Teneo event.
//!
//! Every field a receiver may not get is an `Option` or has a default, and a field this version
//! does not know is kept in `extra`, never refused. A field with a value of the wrong type is
//! never guessed: the event is then dispatched as an
//! [`UnknownEventReceived`](crate::events::UnknownEventReceived) with its raw JSON. Only two
//! things are accepted beyond the plain type: `null` for an optional field (and for a flag, which
//! counts as `false`), and a whole number in text for `smtp_code`.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// A JSON object of the fields this version does not know.
pub type Extra = Map<String, Value>;

/// The message an event is about.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Message {
    /// The `Message-ID` header, with its angle brackets. Complaints have it too.
    #[serde(default)]
    pub message_id: Option<String>,
    /// The envelope sender.
    #[serde(default)]
    pub from: Option<String>,
    /// The recipient. A complaint has none.
    #[serde(default)]
    pub to: Option<String>,
    /// The relay account that sent the message.
    #[serde(default)]
    pub relay_account: Option<String>,
    /// The mail class of the message.
    #[serde(default)]
    pub mail_class: Option<String>,
    /// When Teneo accepted the message, as an ISO 8601 time in UTC.
    #[serde(default)]
    pub queued_at: Option<String>,
    /// The headers the endpoint asked for. Never the subject.
    #[serde(default, deserialize_with = "headers")]
    pub headers: BTreeMap<String, String>,
    /// Fields this version does not know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// What the receiving server answered.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Delivery {
    /// The dedicated IP address that made the connection.
    #[serde(default)]
    pub sending_ip: Option<String>,
    /// The server's reply.
    #[serde(default)]
    pub smtp_response: Option<String>,
    /// The SMTP reply code, such as 250.
    #[serde(default, deserialize_with = "code")]
    pub smtp_code: Option<u16>,
    /// The enhanced status code, such as `2.0.0`.
    #[serde(default)]
    pub enhanced_code: Option<String>,
    /// Fields this version does not know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Why a message bounced or expired.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Bounce {
    /// The bounce category, such as `bad-mailbox`.
    #[serde(default)]
    pub category: Option<String>,
    /// `true` for a bounce, which is final. `false` for an expiry, where Teneo gave up.
    #[serde(default, deserialize_with = "flag")]
    pub permanent: bool,
    /// `true` when sending to this address should stop: `bad-mailbox`, `bad-domain` and
    /// `inactive-mailbox`.
    #[serde(default, deserialize_with = "flag")]
    pub suppress: bool,
    /// Fields this version does not know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A complaint reported through a feedback loop.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Complaint {
    /// Where the report came from, such as `jmrp`.
    #[serde(default)]
    pub source: Option<String>,
    /// The type of the report, such as `abuse`.
    #[serde(default)]
    pub feedback_type: Option<String>,
    /// When the provider reported it, as an ISO 8601 time in UTC.
    #[serde(default)]
    pub reported_at: Option<String>,
    /// The domain of the recipient.
    #[serde(default)]
    pub recipient_domain: Option<String>,
    /// Fields this version does not know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Why Teneo did not send a message: a Flow Protector rule stopped it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DropInfo {
    /// `recipient_blocked`, `recipient_domain_blocked` or `sender_not_registered`.
    #[serde(default)]
    pub reason: Option<String>,
    /// The reason in plain text.
    #[serde(default)]
    pub detail: Option<String>,
    /// Fields this version does not know.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Fields of the `data` of the events with a message.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Data {
    #[serde(default, deserialize_with = "or_default")]
    pub message: Message,
    #[serde(default, deserialize_with = "or_default")]
    pub delivery: Delivery,
    #[serde(default, deserialize_with = "or_default")]
    pub bounce: Bounce,
    #[serde(default, deserialize_with = "or_default")]
    pub complaint: Complaint,
    #[serde(default, deserialize_with = "or_default")]
    pub drop: DropInfo,
    #[serde(default)]
    pub endpoint_id: Option<String>,
}

/// An SMTP code: a whole number from 0 to 65535, as a number or as text, or `null` for none.
fn code<'de, D>(deserializer: D) -> Result<Option<u16>, D::Error>
where
    D: Deserializer<'de>,
{
    use serde::de::Error;

    match Value::deserialize(deserializer)? {
        Value::Null => Ok(None),
        Value::Number(number) => number
            .as_u64()
            .and_then(|code| u16::try_from(code).ok())
            .map(Some)
            .ok_or_else(|| D::Error::custom("not an SMTP code")),
        Value::String(text) => text
            .trim()
            .parse::<u16>()
            .map(Some)
            .map_err(|_| D::Error::custom("not an SMTP code")),
        _ => Err(D::Error::custom("not an SMTP code")),
    }
}

/// A flag: `true` or `false`, and `null` counts as `false`. Nothing else is a flag.
fn flag<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<bool>::deserialize(deserializer)?.unwrap_or_default())
}

/// A value that may be `null`, which counts as the default.
fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// The headers: an object of strings. `null` or an empty list counts as no headers, and a value
/// that is not a string is kept as its JSON text.
fn headers<'de, D>(deserializer: D) -> Result<BTreeMap<String, String>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(match Value::deserialize(deserializer)? {
        Value::Object(map) => map
            .into_iter()
            .map(|(name, value)| match value {
                Value::String(text) => (name, text),
                other => (name, other.to_string()),
            })
            .collect(),
        _ => BTreeMap::new(),
    })
}
