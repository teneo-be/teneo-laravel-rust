//! The events the webhook endpoint dispatches.
//!
//! Teneo sends a batch of 1 to 100 events in one request. For each event in it the endpoint
//! dispatches the typed event for its type, such as [`MessageDelivered`], or
//! [`UnknownEventReceived`] for a type this version does not know, and for an event that does
//! not decode into its typed event (a field of the wrong type, no `id`, no object at all). One
//! such event never fails the batch. The endpoint then dispatches [`EventReceived`], which every
//! event has, so one listener can see all of them.
//!
//! Every typed event holds the decoded data and the raw JSON of the event in `raw`:
//!
//! ```
//! use laravel::event::Event;
//! use teneo_laravel::events::MessageBounced;
//!
//! async fn stop_sending(event: Event<MessageBounced>) -> laravel::Result<()> {
//!     if event.should_suppress() {
//!         let address = event.message.to.as_deref().unwrap_or_default();
//!         // Stop sending to `address`...
//!         # let _ = address;
//!     }
//!     Ok(())
//! }
//! ```

use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

use crate::Refusal;
use crate::data::{Bounce, Complaint, Data, Delivery, DropInfo, Message};

/// The most events Teneo puts in one batch.
pub const MAX_EVENTS: usize = 100;

const KNOWN_TYPES: [&str; 6] = [
    "message.delivered",
    "message.bounced",
    "message.expired",
    "message.complained",
    "message.dropped",
    "webhook.test",
];

/// The batch an event arrived in.
///
/// The envelope is read leniently: a field that is missing, `null` or not a string is `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct BatchInfo {
    /// The batch id, `bat_` and a ULID. A retry of a batch has the same id.
    pub id: Option<String>,
    /// The version of the format, such as `2026-11-01`.
    pub version: Option<String>,
    /// The Teneo account the events belong to.
    pub account: Option<String>,
    /// When the batch was sent, as an ISO 8601 time in UTC.
    pub sent_at: Option<String>,
}

/// A typed webhook event.
pub trait WebhookEvent: Send + Sync + 'static {
    /// The Teneo event type, such as `message.delivered`.
    fn event_type() -> &'static str
    where
        Self: Sized;

    /// The id of the event, `evt_` and a ULID. It is unique for ever, so it is the key against
    /// duplicates.
    fn id(&self) -> &str;

    /// The batch the event arrived in.
    fn batch(&self) -> &BatchInfo;

    /// The whole event as it arrived, unknown fields included.
    fn raw(&self) -> &Value;
}

macro_rules! event {
    ($(#[$doc:meta])* $name:ident, $type:literal { $($(#[$fdoc:meta])* $field:ident: $ty:ty,)* }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq)]
        #[non_exhaustive]
        pub struct $name {
            /// The id of the event.
            pub id: String,
            /// When it happened, as an ISO 8601 time in UTC.
            pub timestamp: Option<String>,
            /// The batch the event arrived in.
            pub batch: BatchInfo,
            $($(#[$fdoc])* pub $field: $ty,)*
            /// The whole event as it arrived, unknown fields included.
            pub raw: Value,
        }

        impl WebhookEvent for $name {
            fn event_type() -> &'static str {
                $type
            }

            fn id(&self) -> &str {
                &self.id
            }

            fn batch(&self) -> &BatchInfo {
                &self.batch
            }

            fn raw(&self) -> &Value {
                &self.raw
            }
        }
    };
}

event! {
    /// `message.delivered`: the receiving server accepted the message.
    MessageDelivered, "message.delivered" {
        /// The message.
        message: Message,
        /// The receiving server's answer.
        delivery: Delivery,
    }
}

event! {
    /// `message.bounced`: the receiving server refused the message for good.
    MessageBounced, "message.bounced" {
        /// The message.
        message: Message,
        /// The receiving server's answer.
        delivery: Delivery,
        /// The category and whether to stop sending to the address.
        bounce: Bounce,
    }
}

event! {
    /// `message.expired`: Teneo gave up after the receiving server kept deferring the message.
    MessageExpired, "message.expired" {
        /// The message.
        message: Message,
        /// The last answer of the receiving server.
        delivery: Delivery,
        /// The category and whether to stop sending to the address.
        bounce: Bounce,
    }
}

event! {
    /// `message.complained`: the recipient reported the message as spam. It has no `to`.
    MessageComplained, "message.complained" {
        /// The message. Only its `message_id` is known.
        message: Message,
        /// The report.
        complaint: Complaint,
    }
}

event! {
    /// `message.dropped`: a Flow Protector rule stopped the message. It was never sent.
    MessageDropped, "message.dropped" {
        /// The message.
        message: Message,
        /// The rule that stopped it.
        drop: DropInfo,
    }
}

event! {
    /// `webhook.test`: the test event of the console's "Send test event".
    WebhookTest, "webhook.test" {
        /// The id of the endpoint that was tested.
        endpoint_id: Option<String>,
    }
}

impl MessageBounced {
    /// Whether to stop sending to this address: `bounce.suppress`.
    #[must_use]
    pub fn should_suppress(&self) -> bool {
        self.bounce.suppress
    }
}

impl MessageExpired {
    /// Whether to stop sending to this address: `bounce.suppress`.
    #[must_use]
    pub fn should_suppress(&self) -> bool {
        self.bounce.suppress
    }
}

/// Any event, dispatched after its typed event.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct EventReceived {
    /// The id of the event, when it has one that is a non-empty string.
    pub id: Option<String>,
    /// The Teneo event type, such as `message.delivered`, when it is a string.
    pub event_type: Option<String>,
    /// When it happened, as an ISO 8601 time in UTC.
    pub timestamp: Option<String>,
    /// The batch the event arrived in.
    pub batch: BatchInfo,
    /// The whole event as it arrived.
    pub raw: Value,
}

/// An event that has no typed event: a type this version does not know, or an event that does
/// not decode into the typed event of its type, such as a field of the wrong type, an `id` that
/// is not a non-empty string, or an element that is not an object. Read it from `raw`. Update the
/// crate to receive a typed event for a new type. [`EventReceived`] follows it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct UnknownEventReceived {
    /// The id of the event, when it has one that is a non-empty string. An event without one is
    /// never checked for duplicates.
    pub id: Option<String>,
    /// The event type, such as `message.some_new_event`, when it is a string.
    pub event_type: Option<String>,
    /// When it happened, as an ISO 8601 time in UTC.
    pub timestamp: Option<String>,
    /// The batch the event arrived in.
    pub batch: BatchInfo,
    /// The whole event as it arrived.
    pub raw: Value,
}

/// An event of a batch, decoded.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Decoded {
    /// `message.delivered`.
    Delivered(MessageDelivered),
    /// `message.bounced`.
    Bounced(MessageBounced),
    /// `message.expired`.
    Expired(MessageExpired),
    /// `message.complained`.
    Complained(MessageComplained),
    /// `message.dropped`.
    Dropped(MessageDropped),
    /// `webhook.test`.
    Test(WebhookTest),
    /// A type this version does not know.
    Unknown(UnknownEventReceived),
}

impl Decoded {
    /// The id of the event. Only an event with a non-empty string `id` has one, and only such an
    /// event is checked for duplicates.
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Delivered(event) => Some(&event.id),
            Self::Bounced(event) => Some(&event.id),
            Self::Expired(event) => Some(&event.id),
            Self::Complained(event) => Some(&event.id),
            Self::Dropped(event) => Some(&event.id),
            Self::Test(event) => Some(&event.id),
            Self::Unknown(event) => event.id.as_deref(),
        }
    }

    /// The Teneo event type, when the event has one that is a string.
    #[must_use]
    pub fn event_type(&self) -> Option<&str> {
        match self {
            Self::Delivered(_) => Some(MessageDelivered::event_type()),
            Self::Bounced(_) => Some(MessageBounced::event_type()),
            Self::Expired(_) => Some(MessageExpired::event_type()),
            Self::Complained(_) => Some(MessageComplained::event_type()),
            Self::Dropped(_) => Some(MessageDropped::event_type()),
            Self::Test(_) => Some(WebhookTest::event_type()),
            Self::Unknown(event) => event.event_type.as_deref(),
        }
    }

    fn received(&self) -> EventReceived {
        let (timestamp, batch, raw) = match self {
            Self::Delivered(e) => (&e.timestamp, &e.batch, &e.raw),
            Self::Bounced(e) => (&e.timestamp, &e.batch, &e.raw),
            Self::Expired(e) => (&e.timestamp, &e.batch, &e.raw),
            Self::Complained(e) => (&e.timestamp, &e.batch, &e.raw),
            Self::Dropped(e) => (&e.timestamp, &e.batch, &e.raw),
            Self::Test(e) => (&e.timestamp, &e.batch, &e.raw),
            Self::Unknown(e) => (&e.timestamp, &e.batch, &e.raw),
        };

        EventReceived {
            id: self.id().map(str::to_owned),
            event_type: self.event_type().map(str::to_owned),
            timestamp: timestamp.clone(),
            batch: batch.clone(),
            raw: raw.clone(),
        }
    }

    /// Dispatches the typed event, then [`EventReceived`].
    ///
    /// # Errors
    ///
    /// Returns the first listener's error.
    pub async fn dispatch(self) -> laravel::Result<()> {
        let received = self.received();
        match self {
            Self::Delivered(event) => laravel::event::dispatch(event).await?,
            Self::Bounced(event) => laravel::event::dispatch(event).await?,
            Self::Expired(event) => laravel::event::dispatch(event).await?,
            Self::Complained(event) => laravel::event::dispatch(event).await?,
            Self::Dropped(event) => laravel::event::dispatch(event).await?,
            Self::Test(event) => laravel::event::dispatch(event).await?,
            Self::Unknown(event) => laravel::event::dispatch(event).await?,
        }

        laravel::event::dispatch(received).await
    }
}

/// A decoded batch.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Batch {
    /// The envelope of the batch.
    pub info: BatchInfo,
    /// The events, in the order they arrived.
    pub events: Vec<Decoded>,
}

/// The envelope as it is on the wire. Every field is kept as raw JSON, so one that is not a
/// string, or that holds a lone surrogate escape, never fails the body.
#[derive(Deserialize)]
struct WireBatch {
    events: Vec<Box<RawValue>>,
    #[serde(default)]
    id: Option<Box<RawValue>>,
    #[serde(default)]
    version: Option<Box<RawValue>>,
    #[serde(default)]
    account: Option<Box<RawValue>>,
    #[serde(default)]
    sent_at: Option<Box<RawValue>>,
}

impl Batch {
    /// Decodes the body of a delivery.
    ///
    /// The envelope is read leniently, and each element of `events` on its own: one that does
    /// not decode into its typed event becomes [`Decoded::Unknown`] with its raw JSON, and never
    /// fails the batch. A batch with no event, or with more than [`MAX_EVENTS`], is decoded as it
    /// is.
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::BadBody`] when the body is not a JSON object with an `events` array.
    pub fn parse(body: &[u8]) -> Result<Self, Refusal> {
        let wire: WireBatch = serde_json::from_slice(body).map_err(|_| Refusal::BadBody)?;
        let info = BatchInfo {
            id: text(wire.id),
            version: text(wire.version),
            account: text(wire.account),
            sent_at: text(wire.sent_at),
        };
        let events = wire
            .events
            .iter()
            .map(|element| decode(&info, value(element.get())))
            .collect();

        Ok(Self { info, events })
    }
}

/// The text of an envelope field, or `None` when it is missing or not a string.
fn text(field: Option<Box<RawValue>>) -> Option<String> {
    serde_json::from_str(field?.get()).ok()
}

/// The JSON text of one element as a value. A lone surrogate escape, which JSON text allows and
/// a string cannot hold, becomes U+FFFD, so the rest of the event is kept.
fn value(json: &str) -> Value {
    serde_json::from_str(json)
        .or_else(|_| serde_json::from_str(&replace_lone_surrogates(json)))
        .unwrap_or(Value::Null)
}

/// The value of the `\uXXXX` escape at `at`, if there is one.
fn escape(bytes: &[u8], at: usize) -> Option<u16> {
    let digits = bytes.get(at..at + 6)?;
    if &digits[..2] != b"\\u" {
        return None;
    }
    u16::from_str_radix(std::str::from_utf8(&digits[2..]).ok()?, 16).ok()
}

fn replace_lone_surrogates(json: &str) -> String {
    let bytes = json.as_bytes();
    let mut out = String::with_capacity(json.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'\\' {
            let width = json[at..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&json[at..at + width]);
            at += width;
            continue;
        }
        match escape(bytes, at) {
            Some(0xD800..=0xDBFF) if matches!(escape(bytes, at + 6), Some(0xDC00..=0xDFFF)) => {
                out.push_str(&json[at..at + 12]);
                at += 12;
            }
            Some(0xD800..=0xDFFF) => {
                out.push('\u{FFFD}');
                at += 6;
            }
            Some(_) => {
                out.push_str(&json[at..at + 6]);
                at += 6;
            }
            None => {
                // Any other escape is a backslash and one more byte, which may be a backslash.
                let end = (at + 2).min(bytes.len());
                out.push_str(&json[at..end]);
                at = end;
            }
        }
    }

    out
}

/// One element of `events`: the typed event when it decodes, else an unknown event.
fn decode(batch: &BatchInfo, raw: Value) -> Decoded {
    let id = raw
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let kind = raw.get("type").and_then(Value::as_str).map(str::to_owned);

    if let (Some(id), Some(kind)) = (&id, &kind)
        && KNOWN_TYPES.contains(&kind.as_str())
        && let Some(decoded) = typed(batch, id, kind, &raw)
    {
        return decoded;
    }

    Decoded::Unknown(UnknownEventReceived {
        id,
        event_type: kind,
        timestamp: raw
            .get("timestamp")
            .and_then(Value::as_str)
            .map(str::to_owned),
        batch: batch.clone(),
        raw,
    })
}

/// The typed event, or `None` when anything in it has a type this version does not read.
fn typed(batch: &BatchInfo, id: &str, kind: &str, raw: &Value) -> Option<Decoded> {
    let timestamp = match raw.get("timestamp") {
        None | Some(Value::Null) => None,
        Some(Value::String(timestamp)) => Some(timestamp.clone()),
        Some(_) => return None,
    };
    let data: Data = match raw.get("data") {
        None | Some(Value::Null) => Data::default(),
        Some(data @ Value::Object(_)) => serde_json::from_value(data.clone()).ok()?,
        Some(_) => return None,
    };
    let (id, batch, raw) = (id.to_owned(), batch.clone(), raw.clone());

    Some(match kind {
        "message.delivered" => Decoded::Delivered(MessageDelivered {
            id,
            timestamp,
            batch,
            message: data.message,
            delivery: data.delivery,
            raw,
        }),
        "message.bounced" => Decoded::Bounced(MessageBounced {
            id,
            timestamp,
            batch,
            message: data.message,
            delivery: data.delivery,
            bounce: data.bounce,
            raw,
        }),
        "message.expired" => Decoded::Expired(MessageExpired {
            id,
            timestamp,
            batch,
            message: data.message,
            delivery: data.delivery,
            bounce: data.bounce,
            raw,
        }),
        "message.complained" => Decoded::Complained(MessageComplained {
            id,
            timestamp,
            batch,
            message: data.message,
            complaint: data.complaint,
            raw,
        }),
        "message.dropped" => Decoded::Dropped(MessageDropped {
            id,
            timestamp,
            batch,
            message: data.message,
            drop: data.drop,
            raw,
        }),
        "webhook.test" => Decoded::Test(WebhookTest {
            id,
            timestamp,
            batch,
            endpoint_id: data.endpoint_id,
            raw,
        }),
        _ => return None,
    })
}
