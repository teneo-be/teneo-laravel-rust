//! The events the webhook endpoint dispatches.
//!
//! Teneo sends a batch of 1 to 100 events in one request. For each event in it the endpoint
//! dispatches the typed event for its type, such as [`MessageDelivered`], or
//! [`UnknownEventReceived`] for a type this version does not know. It then dispatches
//! [`EventReceived`], which every event has, so one listener can see all of them.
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

use crate::Refusal;
use crate::data::{Bounce, Complaint, Data, Delivery, Drop, Message};

/// The most events one batch holds.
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
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BatchInfo {
    /// The batch id, `bat_` and a ULID. A retry of a batch has the same id.
    pub id: String,
    /// The version of the format, such as `2026-11-01`.
    #[serde(default)]
    pub version: Option<String>,
    /// The Teneo account the events belong to.
    #[serde(default)]
    pub account: Option<String>,
    /// When the batch was sent, as an ISO 8601 time in UTC.
    #[serde(default)]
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
        drop: Drop,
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
    /// The id of the event.
    pub id: String,
    /// The Teneo event type, such as `message.delivered`.
    pub event_type: String,
    /// When it happened, as an ISO 8601 time in UTC.
    pub timestamp: Option<String>,
    /// The batch the event arrived in.
    pub batch: BatchInfo,
    /// The whole event as it arrived.
    pub raw: Value,
}

/// An event of a type this version does not know. Update the crate to receive a typed event
/// instead. [`EventReceived`] follows it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct UnknownEventReceived {
    /// The id of the event.
    pub id: String,
    /// The event type, such as `message.some_new_event`.
    pub event_type: String,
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
    /// The id of the event.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Delivered(event) => &event.id,
            Self::Bounced(event) => &event.id,
            Self::Expired(event) => &event.id,
            Self::Complained(event) => &event.id,
            Self::Dropped(event) => &event.id,
            Self::Test(event) => &event.id,
            Self::Unknown(event) => &event.id,
        }
    }

    /// The Teneo event type.
    #[must_use]
    pub fn event_type(&self) -> &str {
        match self {
            Self::Delivered(_) => MessageDelivered::event_type(),
            Self::Bounced(_) => MessageBounced::event_type(),
            Self::Expired(_) => MessageExpired::event_type(),
            Self::Complained(_) => MessageComplained::event_type(),
            Self::Dropped(_) => MessageDropped::event_type(),
            Self::Test(_) => WebhookTest::event_type(),
            Self::Unknown(event) => &event.event_type,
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
            id: self.id().to_owned(),
            event_type: self.event_type().to_owned(),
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
    /// The batch id, `bat_` and a ULID.
    pub info: BatchInfo,
    /// The events, in the order they arrived.
    pub events: Vec<Decoded>,
}

#[derive(Deserialize)]
struct WireBatch {
    #[serde(flatten)]
    info: BatchInfo,
    events: Vec<Value>,
}

#[derive(Deserialize)]
struct WireEvent {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    data: Value,
}

impl Batch {
    /// Decodes the body of a delivery.
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::BadBody`] when the body is not a batch of 1 to 100 events that have an
    /// id and a type. An unknown type or an unknown field is not an error.
    pub fn parse(body: &[u8]) -> Result<Self, Refusal> {
        let wire: WireBatch = serde_json::from_slice(body).map_err(|_| Refusal::BadBody)?;
        if wire.events.is_empty() || wire.events.len() > MAX_EVENTS {
            return Err(Refusal::BadBody);
        }

        let events = wire
            .events
            .into_iter()
            .map(|raw| decode(&wire.info, raw))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            info: wire.info,
            events,
        })
    }
}

fn decode(batch: &BatchInfo, raw: Value) -> Result<Decoded, Refusal> {
    let WireEvent {
        id,
        kind,
        timestamp,
        data,
    } = serde_json::from_value(raw.clone()).map_err(|_| Refusal::BadBody)?;
    // The data of a type this version does not know is not read: it stays in `raw`.
    let known = KNOWN_TYPES.contains(&kind.as_str());
    let data: Data = match data {
        Value::Null => Data::default(),
        data if known => serde_json::from_value(data).map_err(|_| Refusal::BadBody)?,
        _ => Data::default(),
    };
    let batch = batch.clone();

    Ok(match kind.as_str() {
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
        _ => Decoded::Unknown(UnknownEventReceived {
            id,
            event_type: kind,
            timestamp,
            batch,
            raw,
        }),
    })
}
