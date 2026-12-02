//! Two requests that Teneo signed in production, verified and decoded.
//!
//! The test is ignored by default. It reads the recorded requests from the file named by
//! `TENEO_REAL_REQUESTS` (a JSON list of `{webhook-id, webhook-timestamp, webhook-signature,
//! body}`) and the secret from `TENEO_REAL_WEBHOOK_SECRET`. Neither is part of the repository.
//!
//! ```shell
//! TENEO_REAL_REQUESTS=requests.json TENEO_REAL_WEBHOOK_SECRET=whsec_... \
//!     cargo test --test real_payload -- --ignored
//! ```

use std::time::Duration;

use serde_json::Value;
use teneo_laravel::events::{Batch, Decoded};
use teneo_laravel::signature::{verify, verify_at};

#[test]
#[ignore = "needs TENEO_REAL_REQUESTS and TENEO_REAL_WEBHOOK_SECRET"]
fn the_real_requests_verify_and_decode() {
    let path = std::env::var("TENEO_REAL_REQUESTS").expect("TENEO_REAL_REQUESTS is not set");
    let secret =
        std::env::var("TENEO_REAL_WEBHOOK_SECRET").expect("TENEO_REAL_WEBHOOK_SECRET is not set");
    let requests: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(requests.len(), 2);

    let mut seen = Vec::new();
    for request in &requests {
        let text = |name: &str| request[name].as_str().unwrap().to_owned();
        let (id, timestamp, signature) = (
            text("webhook-id"),
            text("webhook-timestamp"),
            text("webhook-signature"),
        );
        let body = text("body");
        let sent_at: i64 = text("webhook-timestamp").parse().unwrap();

        // At the time of the request, because the recording is old. The public default stays.
        verify_at(
            &id,
            &timestamp,
            &signature,
            body.as_bytes(),
            &secret,
            Duration::from_secs(300),
            sent_at,
        )
        .expect("the real request verifies at its own time");
        assert!(
            verify(
                &id,
                &timestamp,
                &signature,
                body.as_bytes(),
                &secret,
                Duration::from_secs(300)
            )
            .is_err(),
            "the recording is outside the tolerance of the clock"
        );

        // A changed body does not verify.
        let altered = body.replace("gmail.com", "gmail.con");
        if altered != body {
            assert!(
                verify_at(
                    &id,
                    &timestamp,
                    &signature,
                    altered.as_bytes(),
                    &secret,
                    Duration::from_secs(300),
                    sent_at
                )
                .is_err()
            );
        }

        let batch = Batch::parse(body.as_bytes()).unwrap();
        assert_eq!(batch.info.id.as_deref(), Some(id.as_str()));
        assert_eq!(batch.events.len(), 1);
        seen.push(batch.events.into_iter().next().unwrap());
    }

    let mut tests = 0;
    let mut delivered = 0;
    for event in seen {
        match event {
            Decoded::Test(event) => {
                tests += 1;
                assert!(event.endpoint_id.unwrap().starts_with("we_"));
            }
            Decoded::Delivered(event) => {
                delivered += 1;
                let to = event.message.to.unwrap();
                assert_eq!(to.rsplit('@').next(), Some("gmail.com"));
                assert_eq!(event.delivery.smtp_code, Some(250));
                assert!(event.message.message_id.unwrap().starts_with('<'));
            }
            other => panic!("unexpected event {other:?}"),
        }
    }
    assert_eq!((tests, delivered), (1, 1));
}
