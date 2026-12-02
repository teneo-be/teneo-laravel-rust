//! Decoding a batch: the fixtures are written to match `Payloads.php` of the console.

mod common;

use common::{BOUNCED, COMPLAINED, DELIVERED, DROPPED, EXPIRED, TEST, batch};
use serde_json::json;
use teneo_laravel::Refusal;
use teneo_laravel::events::{Batch, Decoded, MessageDelivered, WebhookEvent};

fn one(event: &str) -> Decoded {
    let mut parsed = Batch::parse(batch("bat_1", &[event]).as_bytes()).unwrap();
    assert_eq!(parsed.events.len(), 1);
    parsed.events.remove(0)
}

#[test]
fn the_envelope_is_read() {
    let parsed = Batch::parse(batch("bat_01", &[TEST]).as_bytes()).unwrap();

    assert_eq!(parsed.info.id, "bat_01");
    assert_eq!(parsed.info.version.as_deref(), Some("2026-11-01"));
    assert_eq!(parsed.info.account.as_deref(), Some("ACME"));
    assert_eq!(parsed.info.sent_at.as_deref(), Some("2026-12-02T07:52:31Z"));
}

#[test]
fn a_delivered_event() {
    let Decoded::Delivered(event) = one(DELIVERED) else {
        panic!("not delivered");
    };

    assert_eq!(event.id, "evt_01DELIVERED");
    assert_eq!(event.timestamp.as_deref(), Some("2026-12-02T07:52:26Z"));
    assert_eq!(event.message.to.as_deref(), Some("jane@gmail.com"));
    assert_eq!(event.message.from.as_deref(), Some("bram@acme.test"));
    assert_eq!(event.message.message_id.as_deref(), Some("<one@acme.test>"));
    assert_eq!(event.message.relay_account.as_deref(), Some("acme"));
    assert_eq!(event.message.mail_class.as_deref(), Some("acme"));
    assert!(event.message.headers.is_empty());
    assert_eq!(event.delivery.sending_ip.as_deref(), Some("203.0.113.7"));
    assert_eq!(event.delivery.smtp_code, Some(250));
    assert_eq!(event.delivery.enhanced_code.as_deref(), Some("2.0.0"));
    assert_eq!(event.batch.id, "bat_1");
    assert_eq!(event.raw["type"], "message.delivered");
    assert_eq!(MessageDelivered::event_type(), "message.delivered");
    assert_eq!(event.id(), "evt_01DELIVERED");
}

#[test]
fn a_bounced_event_suppresses() {
    let Decoded::Bounced(event) = one(BOUNCED) else {
        panic!("not bounced");
    };

    assert_eq!(event.bounce.category.as_deref(), Some("bad-mailbox"));
    assert!(event.bounce.permanent);
    assert!(event.bounce.suppress);
    assert!(event.should_suppress());
    assert_eq!(event.delivery.smtp_code, Some(550));
    assert_eq!(event.message.headers["X-Campaign"], "spring");
}

#[test]
fn an_expired_event_is_not_permanent() {
    let Decoded::Expired(event) = one(EXPIRED) else {
        panic!("not expired");
    };

    assert_eq!(event.bounce.category.as_deref(), Some("message-expired"));
    assert!(!event.bounce.permanent);
    assert!(!event.should_suppress());
    assert_eq!(event.delivery.smtp_code, Some(451));
}

#[test]
fn a_complaint_has_no_recipient() {
    let Decoded::Complained(event) = one(COMPLAINED) else {
        panic!("not complained");
    };

    assert_eq!(event.message.to, None);
    assert_eq!(
        event.message.message_id.as_deref(),
        Some("<four@acme.test>")
    );
    assert_eq!(event.complaint.source.as_deref(), Some("jmrp"));
    assert_eq!(event.complaint.feedback_type.as_deref(), Some("abuse"));
    assert_eq!(
        event.complaint.recipient_domain.as_deref(),
        Some("outlook.com")
    );
    assert_eq!(
        event.complaint.reported_at.as_deref(),
        Some("2026-12-02T09:00:00Z")
    );
}

#[test]
fn a_dropped_event_has_a_drop_reason() {
    let Decoded::Dropped(event) = one(DROPPED) else {
        panic!("not dropped");
    };

    assert_eq!(event.drop.reason.as_deref(), Some("recipient_blocked"));
    assert_eq!(
        event.drop.detail.as_deref(),
        Some("recipient is on the block list")
    );
    assert_eq!(event.message.to.as_deref(), Some("blocked@example.com"));
}

#[test]
fn a_test_event_has_the_endpoint_id() {
    let Decoded::Test(event) = one(TEST) else {
        panic!("not a test");
    };

    assert_eq!(
        event.endpoint_id.as_deref(),
        Some("we_01M8TVTCTQ2SWD2S1RWFW9S44K")
    );
}

#[test]
fn an_unknown_type_is_kept() {
    let event = r#"{"id":"evt_9","type":"message.deferred","timestamp":"2026-12-02T10:00:00Z","data":["not","an","object"]}"#;
    let Decoded::Unknown(event) = one(event) else {
        panic!("not unknown");
    };

    assert_eq!(event.event_type, "message.deferred");
    assert_eq!(event.id, "evt_9");
    assert_eq!(event.raw["data"], json!(["not", "an", "object"]));
}

#[test]
fn unknown_fields_are_kept_and_never_an_error() {
    let event = r#"{"id":"evt_1","type":"message.bounced","region":"eu","data":{"message":{"to":"a@b.test","tags":["x"],"headers":{}},"delivery":{"asn":64500},"bounce":{"category":"other","permanent":true,"suppress":false,"score":3},"extra_block":{"a":1}}}"#;
    let Decoded::Bounced(event) = one(event) else {
        panic!("not bounced");
    };

    assert_eq!(event.message.extra["tags"], json!(["x"]));
    assert_eq!(event.delivery.extra["asn"], 64500);
    assert_eq!(event.bounce.extra["score"], 3);
    assert_eq!(event.raw["region"], "eu");
    assert_eq!(event.raw["data"]["extra_block"]["a"], 1);
}

#[test]
fn missing_optional_fields_are_none() {
    let event = r#"{"id":"evt_1","type":"message.delivered"}"#;
    let Decoded::Delivered(event) = one(event) else {
        panic!("not delivered");
    };

    assert_eq!(event.timestamp, None);
    assert_eq!(event.message.to, None);
    assert_eq!(event.message.message_id, None);
    assert_eq!(event.delivery.smtp_code, None);
    assert_eq!(event.delivery.sending_ip, None);

    let event = r#"{"id":"evt_2","type":"message.bounced","data":{"message":null,"delivery":{"smtp_code":null,"enhanced_code":null},"bounce":{}}}"#;
    let Decoded::Bounced(event) = one(event) else {
        panic!("not bounced");
    };
    assert_eq!(event.message.to, None);
    assert_eq!(event.delivery.smtp_code, None);
    assert_eq!(event.bounce.category, None);
    assert!(!event.should_suppress());
}

#[test]
fn headers_may_be_an_empty_list() {
    let event = r#"{"id":"evt_1","type":"message.delivered","data":{"message":{"headers":[]}}}"#;
    let Decoded::Delivered(event) = one(event) else {
        panic!("not delivered");
    };
    assert!(event.message.headers.is_empty());
}

#[test]
fn a_batch_keeps_the_order_of_its_events() {
    let body = batch(
        "bat_1",
        &[DELIVERED, BOUNCED, EXPIRED, COMPLAINED, DROPPED, TEST],
    );
    let parsed = Batch::parse(body.as_bytes()).unwrap();
    let types: Vec<_> = parsed.events.iter().map(Decoded::event_type).collect();

    assert_eq!(
        types,
        [
            "message.delivered",
            "message.bounced",
            "message.expired",
            "message.complained",
            "message.dropped",
            "webhook.test"
        ]
    );
}

#[test]
fn a_batch_of_100_events_decodes_and_101_is_refused() {
    let events: Vec<String> = (0..101)
        .map(|n| format!(r#"{{"id":"evt_{n}","type":"webhook.test","data":{{}}}}"#))
        .collect();
    let refs = |count: usize| {
        events[..count]
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    };

    let ok = Batch::parse(batch("bat_1", &refs(100)).as_bytes()).unwrap();
    assert_eq!(ok.events.len(), 100);
    assert_eq!(
        Batch::parse(batch("bat_1", &refs(101)).as_bytes()),
        Err(Refusal::BadBody)
    );
}

#[test]
fn bodies_that_are_not_batches_are_refused() {
    for body in [
        "",
        "not json",
        "[]",
        r#"{"id":"bat_1"}"#,
        r#"{"id":"bat_1","events":[]}"#,
        r#"{"events":[{"id":"evt_1","type":"webhook.test"}]}"#,
        r#"{"id":"bat_1","events":[{"type":"webhook.test"}]}"#,
        r#"{"id":"bat_1","events":[{"id":"evt_1"}]}"#,
        r#"{"id":"bat_1","events":["text"]}"#,
        r#"{"id":"bat_1","events":[{"id":"evt_1","type":"message.delivered","data":"text"}]}"#,
    ] {
        assert_eq!(
            Batch::parse(body.as_bytes()),
            Err(Refusal::BadBody),
            "{body}"
        );
    }
}
