//! Decoding a batch: the fixtures are written to match `Payloads.php` of the console.

mod common;

use common::{BOUNCED, COMPLAINED, DELIVERED, DROPPED, EXPIRED, TEST, batch};
use serde_json::json;
use teneo_laravel::Refusal;
use teneo_laravel::events::{Batch, Decoded, MessageDelivered, UnknownEventReceived, WebhookEvent};

fn one(event: &str) -> Decoded {
    let mut parsed = Batch::parse(batch("bat_1", &[event]).as_bytes()).unwrap();
    assert_eq!(parsed.events.len(), 1);
    parsed.events.remove(0)
}

#[test]
fn the_envelope_is_read() {
    let parsed = Batch::parse(batch("bat_01", &[TEST]).as_bytes()).unwrap();

    assert_eq!(parsed.info.id.as_deref(), Some("bat_01"));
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
    assert_eq!(event.batch.id.as_deref(), Some("bat_1"));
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

    assert_eq!(event.event_type.as_deref(), Some("message.deferred"));
    assert_eq!(event.id.as_deref(), Some("evt_9"));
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
    let types: Vec<_> = parsed
        .events
        .iter()
        .map(|event| event.event_type().unwrap())
        .collect();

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
fn a_batch_of_any_size_is_decoded_as_it_is() {
    let events: Vec<String> = (0..101)
        .map(|n| format!(r#"{{"id":"evt_{n}","type":"webhook.test","data":{{}}}}"#))
        .collect();
    let refs = |count: usize| {
        events[..count]
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    };

    for count in [0, 100, 101] {
        let parsed = Batch::parse(batch("bat_1", &refs(count)).as_bytes()).unwrap();
        assert_eq!(parsed.events.len(), count);
    }
}

#[test]
fn only_a_body_without_an_events_array_is_refused() {
    for body in [
        "",
        "not json",
        "[]",
        "null",
        r#""text""#,
        r#"{"id":"bat_1"}"#,
        r#"{"id":"bat_1","events":null}"#,
        r#"{"id":"bat_1","events":{}}"#,
        r#"{"id":"bat_1","events":"x"}"#,
    ] {
        assert_eq!(
            Batch::parse(body.as_bytes()),
            Err(Refusal::BadBody),
            "{body}"
        );
    }
}

fn unknown(event: &str) -> UnknownEventReceived {
    match one(event) {
        Decoded::Unknown(event) => event,
        other => panic!("not unknown: {other:?}"),
    }
}

#[test]
fn the_envelope_is_read_leniently() {
    let info = |body: &str| Batch::parse(body.as_bytes()).unwrap().info;

    let empty = info(r#"{"events":[]}"#);
    assert_eq!(
        (empty.id, empty.version, empty.account, empty.sent_at),
        (None, None, None, None)
    );

    let odd = info(
        r#"{"id":7,"version":20261101,"account":["a"],"sent_at":null,"extra":{"a":1},"events":[]}"#,
    );
    assert_eq!(
        (odd.id, odd.version, odd.account, odd.sent_at),
        (None, None, None, None)
    );

    let full = info(r#"{"id":"bat_1","version":"v","account":"A","sent_at":"t","events":[]}"#);
    assert_eq!(full.id.as_deref(), Some("bat_1"));
    assert_eq!(full.sent_at.as_deref(), Some("t"));

    // A lone surrogate in an envelope field does not fail the body either.
    let lone = info(r#"{"id":"bat_\ud83d","account":"A","events":[]}"#);
    assert_eq!((lone.id, lone.account.as_deref()), (None, Some("A")));
}

#[test]
fn an_element_that_is_not_an_event_is_unknown_with_its_raw_json() {
    // `[]` is what the sender emits for a row it could not decode.
    let event = unknown("[]");
    assert_eq!((event.id, event.event_type), (None, None));
    assert_eq!(event.raw, json!([]));

    for element in ["null", "5", r#""text""#, "{}"] {
        let event = unknown(element);
        assert_eq!((event.id, event.event_type), (None, None), "{element}");
    }
}

#[test]
fn an_event_that_does_not_decode_is_unknown_with_its_id_and_type() {
    let message = r#""message":{"message_id":"<one@acme.test>","from":"bram@acme.test","to":"jane@gmail.com","relay_account":"acme","mail_class":"acme","queued_at":"2026-12-02T07:52:26Z","headers":{}}"#;
    let cases = [
        (
            "smtp_code as text that is no number",
            DELIVERED.replace(r#""smtp_code":250"#, r#""smtp_code":"abc""#),
        ),
        (
            "smtp_code out of range",
            DELIVERED.replace(r#""smtp_code":250"#, r#""smtp_code":70000"#),
        ),
        (
            "smtp_code negative",
            DELIVERED.replace(r#""smtp_code":250"#, r#""smtp_code":-1"#),
        ),
        (
            "smtp_code float",
            DELIVERED.replace(r#""smtp_code":250"#, r#""smtp_code":250.5"#),
        ),
        (
            "to as an array",
            DELIVERED.replace(r#""to":"jane@gmail.com""#, r#""to":["a@b.test"]"#),
        ),
        (
            "timestamp as a number",
            DELIVERED.replace(
                r#""timestamp":"2026-12-02T07:52:26Z""#,
                r#""timestamp":1796198400"#,
            ),
        ),
        (
            "suppress as 1",
            BOUNCED.replace(r#""suppress":true"#, r#""suppress":1"#),
        ),
        (
            "message as a list",
            DELIVERED.replace(message, r#""message":[]"#),
        ),
        (
            "data as text",
            r#"{"id":"evt_1","type":"message.delivered","data":"x"}"#.to_owned(),
        ),
        (
            "data as a list",
            r#"{"id":"evt_1","type":"message.delivered","data":[]}"#.to_owned(),
        ),
        (
            "endpoint_id as a number",
            r#"{"id":"evt_1","type":"webhook.test","data":{"endpoint_id":7}}"#.to_owned(),
        ),
    ];

    for (name, event) in cases {
        let wanted = serde_json::from_str::<serde_json::Value>(&event).unwrap();
        let event = unknown(&event);

        assert_eq!(
            event.event_type.as_deref(),
            wanted["type"].as_str(),
            "{name}"
        );
        assert_eq!(event.id.as_deref(), wanted["id"].as_str(), "{name}");
        assert_eq!(event.raw, wanted, "{name}");
    }
}

#[test]
fn what_is_cheap_and_unambiguous_is_accepted() {
    // A whole number as text, and null for an optional field or a flag.
    let event = DELIVERED
        .replace(r#""smtp_code":250"#, r#""smtp_code":"250""#)
        .replace(r#""to":"jane@gmail.com""#, r#""to":null"#);
    let Decoded::Delivered(event) = one(&event) else {
        panic!("not delivered");
    };
    assert_eq!(event.delivery.smtp_code, Some(250));
    assert_eq!(event.message.to, None);

    let event = BOUNCED.replace(r#""permanent":true"#, r#""permanent":null"#);
    let Decoded::Bounced(event) = one(&event) else {
        panic!("not bounced");
    };
    assert!(!event.bounce.permanent);
    assert!(event.should_suppress());

    let event =
        r#"{"id":"evt_1","type":"webhook.test","timestamp":null,"data":{"endpoint_id":null}}"#;
    let Decoded::Test(event) = one(event) else {
        panic!("not a test event");
    };
    assert_eq!((event.timestamp, event.endpoint_id), (None, None));
}

#[test]
fn an_event_without_a_usable_id_is_unknown_and_has_no_id() {
    for id in [r#""""#, "null", "5", r#"["x"]"#] {
        let event = format!(r#"{{"id":{id},"type":"webhook.test","data":{{}}}}"#);
        let event = unknown(&event);
        assert_eq!(event.id, None, "{id}");
        assert_eq!(event.event_type.as_deref(), Some("webhook.test"), "{id}");
    }
    let event = unknown(r#"{"type":"message.delivered","data":{}}"#);
    assert_eq!(event.id, None);
}

#[test]
fn a_lone_surrogate_escape_does_not_fail_the_batch() {
    let event = DELIVERED
        .replace(
            "250 2.0.0 OK",
            r"250 \ud83d lone \ude00 and \\ud83d and 😀 pair",
        )
        .replace("evt_01", "evt_02");
    let body = batch("bat_1", &[TEST, &event, TEST]);
    let parsed = Batch::parse(body.as_bytes()).unwrap();

    assert_eq!(parsed.events.len(), 3);
    let Decoded::Delivered(event) = &parsed.events[1] else {
        panic!("not delivered");
    };
    assert_eq!(
        event.delivery.smtp_response.as_deref(),
        Some("250 \u{FFFD} lone \u{FFFD} and \\ud83d and \u{1F600} pair")
    );
}
