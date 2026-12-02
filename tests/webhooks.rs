//! The webhook endpoint and its events.

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use common::{
    BOUNCED, COMPLAINED, DELIVERED, DROPPED, EXPIRED, PATH, SECRET, TEST, app, batch, deliver, now,
    webhook_app,
};
use laravel::event::{self, Event};
use laravel::testing::prelude::*;
use serde_json::json;
use teneo_laravel::events::{
    EventReceived, MessageBounced, MessageComplained, MessageDelivered, MessageDropped,
    MessageExpired, UnknownEventReceived, WebhookTest,
};
use teneo_laravel::testing::sign;

fn several() -> String {
    batch(
        "bat_1",
        &[DELIVERED, BOUNCED, EXPIRED, COMPLAINED, DROPPED, TEST],
    )
}

#[laravel::test(app = webhook_app)]
async fn dispatches_each_event_of_a_batch_once(app: Application) {
    let events = event::fake();

    deliver(&app, PATH, SECRET, &several())
        .await
        .assert_status(200)
        .assert_exact_json(json!({ "status": "ok" }));

    events
        .assert_dispatched_times::<MessageDelivered>(1)
        .assert_dispatched_times::<MessageBounced>(1)
        .assert_dispatched_times::<MessageExpired>(1)
        .assert_dispatched_times::<MessageComplained>(1)
        .assert_dispatched_times::<MessageDropped>(1)
        .assert_dispatched_times::<WebhookTest>(1)
        .assert_dispatched_times::<EventReceived>(6)
        .assert_not_dispatched::<UnknownEventReceived>()
        .assert_dispatched_where::<MessageBounced>(|event| {
            event.should_suppress() && event.message.to.as_deref() == Some("gone@example.com")
        })
        .assert_dispatched_where::<MessageDropped>(|event| {
            event.drop.reason.as_deref() == Some("recipient_blocked")
        })
        .assert_dispatched_where::<EventReceived>(|event| {
            event.event_type == "message.complained" && event.batch.id == "bat_1"
        });
}

#[laravel::test(app = webhook_app)]
async fn an_unknown_type_is_acknowledged(app: Application) {
    let events = event::fake();
    let unknown = r#"{"id":"evt_new","type":"message.deferred","data":{"x":1}}"#;

    deliver(&app, PATH, SECRET, &batch("bat_2", &[unknown]))
        .await
        .assert_status(200);

    events
        .assert_dispatched_where::<UnknownEventReceived>(|event| {
            event.event_type == "message.deferred" && event.raw["data"]["x"] == 1
        })
        .assert_dispatched_times::<EventReceived>(1)
        .assert_not_dispatched::<MessageDelivered>();
}

#[laravel::test(app = webhook_app)]
async fn a_wrong_signature_answers_401_with_the_reason(app: Application) {
    let events = event::fake();

    deliver(
        &app,
        PATH,
        "whsec_d3Jvbmcgc2VjcmV0IHdyb25nIHNlY3JldCE=",
        &several(),
    )
    .await
    .assert_status(401)
    .assert_exact_json(json!({ "error": "Invalid signature", "reason": "signature_mismatch" }));

    events.assert_nothing_dispatched();
}

#[laravel::test(app = webhook_app)]
async fn missing_headers_answer_401(app: Application) {
    let events = event::fake();

    app.post(PATH)
        .body(several())
        .await
        .assert_status(401)
        .assert_json_path("reason", "missing_header");

    events.assert_nothing_dispatched();
}

#[laravel::test(app = webhook_app)]
async fn an_old_timestamp_answers_401(app: Application) {
    let events = event::fake();
    let body = several();
    let old = now() - 3_600;

    app.post(PATH)
        .header("webhook-id", "bat_1")
        .header("webhook-timestamp", old.to_string())
        .header("webhook-signature", sign(SECRET, "bat_1", old, &body))
        .body(body)
        .await
        .assert_status(401)
        .assert_json_path("reason", "timestamp_out_of_tolerance");

    events.assert_nothing_dispatched();
}

#[laravel::test(app = webhook_app)]
async fn a_signed_body_that_is_no_batch_answers_400(app: Application) {
    let events = event::fake();

    deliver(&app, PATH, SECRET, r#"{"hello":"world"}"#)
        .await
        .assert_status(400)
        .assert_json_path("reason", "bad_body");

    events.assert_nothing_dispatched();
}

#[laravel::test]
async fn no_route_without_a_secret() {
    let app = app(&[]);

    app.scope(async || {
        deliver(&app, PATH, SECRET, &several())
            .await
            .assert_status(404);
    })
    .await;
}

fn custom_route_without_secret() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .replace_env(laravel::config::Env::from_iter([("APP_ENV", "testing")]))
        .with_providers(|providers| {
            providers.add(teneo_laravel::TeneoServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.routes(|route| {
                route.post("/hooks/teneo", teneo_laravel::webhooks::handle);
            });
        })
        .create()
}

#[laravel::test(app = custom_route_without_secret)]
async fn a_custom_route_without_a_secret_answers_500(app: Application) {
    let events = event::fake();

    deliver(&app, "/hooks/teneo", SECRET, &several())
        .await
        .assert_status(500);

    events.assert_nothing_dispatched();
}

#[laravel::test]
async fn a_secret_that_is_not_a_key_answers_500() {
    let app = app(&[("TENEO_WEBHOOK_SECRET", "whsec_!!!")]);

    app.scope(async || {
        let events = event::fake();
        deliver(&app, PATH, SECRET, &several())
            .await
            .assert_status(500);
        events.assert_nothing_dispatched();
    })
    .await;
}

#[laravel::test]
async fn the_path_can_be_changed() {
    let app = app(&[
        ("TENEO_WEBHOOK_SECRET", SECRET),
        ("TENEO_WEBHOOK_PATH", "hooks/teneo/"),
    ]);

    app.scope(async || {
        let _events = event::fake();
        deliver(&app, "/hooks/teneo", SECRET, &several())
            .await
            .assert_status(200);
        deliver(&app, PATH, SECRET, &several())
            .await
            .assert_status(404);
    })
    .await;
}

#[laravel::test]
async fn the_tolerance_can_be_changed() {
    let app = app(&[
        ("TENEO_WEBHOOK_SECRET", SECRET),
        ("TENEO_WEBHOOK_TOLERANCE", "10"),
    ]);

    app.scope(async || {
        let _events = event::fake();
        let body = several();
        let late = now() - 60;

        app.post(PATH)
            .header("webhook-id", "bat_1")
            .header("webhook-timestamp", late.to_string())
            .header("webhook-signature", sign(SECRET, "bat_1", late, &body))
            .body(body)
            .await
            .assert_status(401)
            .assert_json_path("reason", "timestamp_out_of_tolerance");
    })
    .await;
}

// A listener that always fails.
async fn fail(_: Event<MessageExpired>) -> laravel::Result<()> {
    Err(laravel::Error::msg("the database is down"))
}

fn failing_listener_app() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .replace_env(laravel::config::Env::from_iter([(
            "TENEO_WEBHOOK_SECRET",
            SECRET,
        )]))
        .with_providers(|providers| {
            providers.add(teneo_laravel::TeneoServiceProvider);
        })
        .with_events(|events, _| {
            events.listen(fail);
        })
        .create()
}

#[laravel::test(app = failing_listener_app)]
async fn a_failing_listener_answers_500_so_teneo_retries(app: Application) {
    deliver(&app, PATH, SECRET, &batch("bat_3", &[EXPIRED]))
        .await
        .assert_status(500);
}

#[laravel::test(app = webhook_app)]
async fn a_retried_batch_after_success_dispatches_nothing_new(app: Application) {
    let events = event::fake();
    let body = several();

    deliver(&app, PATH, SECRET, &body).await.assert_status(200);
    // The same batch id, the same event ids, a new timestamp and signature, as a retry has.
    deliver(&app, PATH, SECRET, &body).await.assert_status(200);

    events
        .assert_dispatched_times::<MessageDelivered>(1)
        .assert_dispatched_times::<MessageBounced>(1)
        .assert_dispatched_times::<EventReceived>(6);
}

#[laravel::test]
async fn without_dedupe_a_retried_batch_dispatches_again() {
    let app = app(&[
        ("TENEO_WEBHOOK_SECRET", SECRET),
        ("TENEO_WEBHOOK_DEDUPE", "false"),
    ]);

    app.scope(async || {
        let events = event::fake();
        let body = several();
        deliver(&app, PATH, SECRET, &body).await.assert_status(200);
        deliver(&app, PATH, SECRET, &body).await.assert_status(200);

        events.assert_dispatched_times::<MessageDelivered>(2);
    })
    .await;
}

static DELIVERED_RUNS: AtomicUsize = AtomicUsize::new(0);
static BOUNCED_RUNS: AtomicUsize = AtomicUsize::new(0);
static BOUNCED_FAILS: AtomicBool = AtomicBool::new(true);

async fn count_delivered(_: Event<MessageDelivered>) {
    DELIVERED_RUNS.fetch_add(1, Ordering::SeqCst);
}

async fn bounced_fails_once(_: Event<MessageBounced>) -> laravel::Result<()> {
    BOUNCED_RUNS.fetch_add(1, Ordering::SeqCst);
    if BOUNCED_FAILS.load(Ordering::SeqCst) {
        return Err(laravel::Error::msg("the database is down"));
    }
    Ok(())
}

fn retry_app() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .replace_env(laravel::config::Env::from_iter([(
            "TENEO_WEBHOOK_SECRET",
            SECRET,
        )]))
        .with_providers(|providers| {
            providers.add(teneo_laravel::TeneoServiceProvider);
        })
        .with_events(|events, _| {
            events.listen(count_delivered);
            events.listen(bounced_fails_once);
        })
        .create()
}

#[laravel::test(app = retry_app)]
async fn a_retry_after_a_failing_listener_redispatches_only_what_did_not_succeed(app: Application) {
    let second_delivery = DELIVERED.replace("evt_01DELIVERED", "evt_02DELIVERED");
    let body = batch("bat_4", &[DELIVERED, BOUNCED, &second_delivery]);

    // First attempt: the first event succeeds, the bounce listener fails, the batch stops.
    deliver(&app, PATH, SECRET, &body).await.assert_status(500);
    assert_eq!(DELIVERED_RUNS.load(Ordering::SeqCst), 1);
    assert_eq!(BOUNCED_RUNS.load(Ordering::SeqCst), 1);

    // The retry: the delivered event is skipped, the bounce runs again, the last event runs.
    BOUNCED_FAILS.store(false, Ordering::SeqCst);
    deliver(&app, PATH, SECRET, &body).await.assert_status(200);
    assert_eq!(DELIVERED_RUNS.load(Ordering::SeqCst), 2);
    assert_eq!(BOUNCED_RUNS.load(Ordering::SeqCst), 2);

    // A third delivery of the same batch does nothing.
    deliver(&app, PATH, SECRET, &body).await.assert_status(200);
    assert_eq!(DELIVERED_RUNS.load(Ordering::SeqCst), 2);
    assert_eq!(BOUNCED_RUNS.load(Ordering::SeqCst), 2);
}
