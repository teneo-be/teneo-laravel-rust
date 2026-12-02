#![allow(dead_code)]

use std::time::{SystemTime, UNIX_EPOCH};

use laravel::Application;
use laravel::config::Env;
use laravel::mail::Address;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use teneo_laravel::TeneoServiceProvider;
use teneo_laravel::testing::sign;

/// A secret made for the tests.
pub const SECRET: &str = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";

pub const PATH: &str = "/teneo/webhook";

/// An application with the Teneo provider and the environment `vars`.
pub fn app(vars: &[(&str, &str)]) -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .replace_env(Env::from_iter(vars.iter().copied()))
        .with_providers(|providers| {
            providers.add(TeneoServiceProvider);
        })
        .with_config(|config, _| {
            config.mail.from = Address::new("hello@acme.test").with_name("Acme");
        })
        .create()
}

/// An application with the webhook secret set.
pub fn webhook_app() -> Application {
    app(&[("TENEO_WEBHOOK_SECRET", SECRET)])
}

pub fn now() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap()
}

/// Posts `body` to `path`, signed with `secret` now, with the batch id as the delivery id.
pub async fn deliver(app: &Application, path: &str, secret: &str, body: &str) -> TestResponse {
    let id = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| value["id"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "bat_test".to_owned());
    let timestamp = now();

    app.post(path)
        .header("webhook-id", id.as_str())
        .header("webhook-timestamp", timestamp.to_string())
        .header("webhook-signature", sign(secret, &id, timestamp, body))
        .header("Content-Type", "application/json")
        .body(body.to_owned())
        .await
}

/// A batch envelope around `events`, which are JSON texts.
pub fn batch(id: &str, events: &[&str]) -> String {
    format!(
        r#"{{"id":"{id}","version":"2026-11-01","account":"ACME","sent_at":"2026-12-02T07:52:31Z","events":[{}]}}"#,
        events.join(",")
    )
}

pub const DELIVERED: &str = r#"{"id":"evt_01DELIVERED","type":"message.delivered","timestamp":"2026-12-02T07:52:26Z","data":{"message":{"message_id":"<one@acme.test>","from":"bram@acme.test","to":"jane@gmail.com","relay_account":"acme","mail_class":"acme","queued_at":"2026-12-02T07:52:26Z","headers":{}},"delivery":{"sending_ip":"203.0.113.7","smtp_response":"250 2.0.0 OK","smtp_code":250,"enhanced_code":"2.0.0"}}}"#;

pub const BOUNCED: &str = r#"{"id":"evt_01BOUNCED","type":"message.bounced","timestamp":"2026-12-02T07:53:00Z","data":{"message":{"message_id":"<two@acme.test>","from":"bram@acme.test","to":"gone@example.com","relay_account":"acme","mail_class":"acme","queued_at":"2026-12-02T07:52:00Z","headers":{"X-Campaign":"spring"}},"delivery":{"sending_ip":"203.0.113.7","smtp_response":"550 5.1.1 No such user","smtp_code":550,"enhanced_code":"5.1.1"},"bounce":{"category":"bad-mailbox","permanent":true,"suppress":true}}}"#;

pub const EXPIRED: &str = r#"{"id":"evt_01EXPIRED","type":"message.expired","timestamp":"2026-12-02T08:00:00Z","data":{"message":{"message_id":"<three@acme.test>","from":"bram@acme.test","to":"slow@example.com","relay_account":"acme","mail_class":"acme","queued_at":"2026-11-30T08:00:00Z","headers":{}},"delivery":{"sending_ip":"203.0.113.7","smtp_response":"451 4.7.1 try later","smtp_code":451,"enhanced_code":"4.7.1"},"bounce":{"category":"message-expired","permanent":false,"suppress":false}}}"#;

pub const COMPLAINED: &str = r#"{"id":"evt_01COMPLAINED","type":"message.complained","timestamp":"2026-12-02T09:00:00Z","data":{"message":{"message_id":"<four@acme.test>"},"complaint":{"source":"jmrp","feedback_type":"abuse","reported_at":"2026-12-02T09:00:00Z","recipient_domain":"outlook.com"}}}"#;

pub const DROPPED: &str = r#"{"id":"evt_01DROPPED","type":"message.dropped","timestamp":"2026-12-02T09:30:00Z","data":{"message":{"message_id":"<five@acme.test>","from":"bram@acme.test","to":"blocked@example.com","relay_account":"acme","mail_class":"acme","queued_at":"2026-12-02T09:30:00Z","headers":{}},"drop":{"reason":"recipient_blocked","detail":"recipient is on the block list"}}}"#;

pub const TEST: &str = r#"{"id":"evt_01TEST","type":"webhook.test","timestamp":"2026-12-02T07:52:22Z","data":{"endpoint_id":"we_01M8TVTCTQ2SWD2S1RWFW9S44K"}}"#;
