//! The webhook endpoint and its events.

mod common;

use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};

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
            event.event_type.as_deref() == Some("message.complained")
                && event.batch.id.as_deref() == Some("bat_1")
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
            event.event_type.as_deref() == Some("message.deferred") && event.raw["data"]["x"] == 1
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

// A listener that fails with the status in `CODE`.
static CODE: AtomicU16 = AtomicU16::new(500);
static STATUS_RUNS: AtomicUsize = AtomicUsize::new(0);

async fn fail_with_status(_: Event<MessageDelivered>) -> laravel::Result<()> {
    STATUS_RUNS.fetch_add(1, Ordering::SeqCst);
    Err(laravel::Error::new(
        CODE.load(Ordering::SeqCst),
        std::io::Error::other("secret internal detail"),
    ))
}

fn status_app() -> Application {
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
            events.listen(fail_with_status);
        })
        .create()
}

#[laravel::test(app = status_app)]
async fn every_listener_error_answers_500_whatever_status_it_carries(app: Application) {
    for code in [200, 204, 302, 400, 401, 404, 410, 418, 500, 503] {
        CODE.store(code, Ordering::SeqCst);
        let before = STATUS_RUNS.load(Ordering::SeqCst);
        let body = batch("bat_status", &[DELIVERED]);

        let response = deliver(&app, PATH, SECRET, &body).await;
        response.assert_status(500);
        response
            .assert_exact_json(json!({ "error": "Listener failed", "reason": "listener_failed" }));
        assert!(!response.text().contains("secret internal detail"));

        // The event that failed is not marked handled: the retry runs its listener again.
        deliver(&app, PATH, SECRET, &body).await.assert_status(500);
        assert_eq!(STATUS_RUNS.load(Ordering::SeqCst), before + 2, "{code}");
    }
}

static TYPED_RUNS: AtomicUsize = AtomicUsize::new(0);
static ANY_RUNS: AtomicUsize = AtomicUsize::new(0);

async fn typed_listener(_: Event<MessageDelivered>) {
    TYPED_RUNS.fetch_add(1, Ordering::SeqCst);
}

async fn generic_listener_fails_once(_: Event<EventReceived>) -> laravel::Result<()> {
    if ANY_RUNS.fetch_add(1, Ordering::SeqCst) == 0 {
        return Err(laravel::Error::msg("down"));
    }
    Ok(())
}

fn two_stage_app() -> Application {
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
            events.listen(typed_listener);
            events.listen(generic_listener_fails_once);
        })
        .create()
}

#[laravel::test(app = two_stage_app)]
async fn the_typed_listener_runs_again_when_a_later_listener_of_the_same_event_fails(
    app: Application,
) {
    let body = batch("bat_two", &[DELIVERED]);

    deliver(&app, PATH, SECRET, &body).await.assert_status(500);
    assert_eq!(TYPED_RUNS.load(Ordering::SeqCst), 1);

    // Marked handled only when all its listeners succeeded: the typed one runs again.
    deliver(&app, PATH, SECRET, &body).await.assert_status(200);
    assert_eq!(TYPED_RUNS.load(Ordering::SeqCst), 2);

    deliver(&app, PATH, SECRET, &body).await.assert_status(200);
    assert_eq!(TYPED_RUNS.load(Ordering::SeqCst), 2);
}

#[laravel::test(app = webhook_app)]
async fn a_batch_with_events_that_do_not_decode_answers_200(app: Application) {
    let events = event::fake();
    let broken = [
        "[]".to_owned(),
        DELIVERED
            .replace("evt_01", "evt_a1")
            .replace(r#""smtp_code":250"#, r#""smtp_code":"abc""#),
        DELIVERED
            .replace("evt_01", "evt_a2")
            .replace(r#""smtp_code":250"#, r#""smtp_code":70000"#),
        DELIVERED
            .replace("evt_01", "evt_a3")
            .replace(r#""to":"jane@gmail.com""#, r#""to":["a@b.test"]"#),
        DELIVERED.replace("evt_01", "evt_a4").replace(
            r#""timestamp":"2026-12-02T07:52:26Z""#,
            r#""timestamp":1796198400"#,
        ),
        BOUNCED
            .replace("evt_01", "evt_a5")
            .replace(r#""suppress":true"#, r#""suppress":1"#),
        r#"{"id":"evt_a6","type":"message.delivered","data":{"message":[]}}"#.to_owned(),
        r#"{"id":"evt_a7","type":"webhook.test","data":{"endpoint_id":7}}"#.to_owned(),
        DELIVERED
            .replace("evt_01", "evt_a8")
            .replace("250 2.0.0 OK", r"250 \ud83d broken"),
    ];
    let mut all: Vec<&str> = broken.iter().map(String::as_str).collect();
    all.push(DELIVERED);
    all.push(TEST);

    deliver(&app, PATH, SECRET, &batch("bat_broken", &all))
        .await
        .assert_status(200)
        .assert_exact_json(json!({ "status": "ok" }));

    // The lone surrogate event still decodes typed, the others go the unknown way, and the good
    // events after the broken ones are dispatched.
    events
        .assert_dispatched_times::<UnknownEventReceived>(8)
        .assert_dispatched_times::<MessageDelivered>(2)
        .assert_dispatched_times::<WebhookTest>(1)
        .assert_dispatched_times::<EventReceived>(11)
        .assert_dispatched_where::<UnknownEventReceived>(|event| {
            event.id.is_none() && event.raw == json!([])
        })
        .assert_dispatched_where::<UnknownEventReceived>(|event| {
            event.id.as_deref() == Some("evt_a1DELIVERED")
                && event.event_type.as_deref() == Some("message.delivered")
        });
}

#[laravel::test(app = webhook_app)]
async fn a_body_with_an_odd_envelope_is_dispatched(app: Application) {
    let events = event::fake();
    let body = r#"{"id":5,"version":20261101,"account":null,"extra":[],"events":[{"id":"evt_env","type":"webhook.test","data":{}}]}"#;

    deliver(&app, PATH, SECRET, body).await.assert_status(200);

    events.assert_dispatched_where::<WebhookTest>(|event| {
        event.batch.id.is_none() && event.batch.version.is_none()
    });
}

#[laravel::test(app = webhook_app)]
async fn an_empty_events_array_is_acknowledged(app: Application) {
    let events = event::fake();

    deliver(&app, PATH, SECRET, r#"{"id":"bat_e","events":[]}"#)
        .await
        .assert_status(200);

    events.assert_nothing_dispatched();
}

#[laravel::test(app = webhook_app)]
async fn events_without_an_id_are_never_deduplicated(app: Application) {
    let events = event::fake();
    let a = r#"{"id":"","type":"message.expired","data":{}}"#;
    let b = r#"{"id":"","type":"message.complained","data":{}}"#;
    let c = r#"{"type":"webhook.test","data":{}}"#;
    let d = r#"{"id":7,"type":"webhook.test","data":{}}"#;
    let body = batch("bat_noid", &[a, b, c, d]);

    deliver(&app, PATH, SECRET, &body).await.assert_status(200);
    deliver(&app, PATH, SECRET, &body).await.assert_status(200);

    // None of them shares a cache key: every one runs, every time, through the unknown path.
    events
        .assert_dispatched_times::<UnknownEventReceived>(8)
        .assert_dispatched_times::<EventReceived>(8)
        .assert_not_dispatched::<MessageExpired>()
        .assert_not_dispatched::<MessageComplained>()
        .assert_not_dispatched::<WebhookTest>();
}

#[laravel::test(app = webhook_app)]
async fn the_second_event_with_the_same_id_in_one_batch_is_skipped(app: Application) {
    let events = event::fake();
    let other = BOUNCED.replace("evt_01BOUNCED", "evt_01DELIVERED");

    deliver(
        &app,
        PATH,
        SECRET,
        &batch("bat_dup", &[DELIVERED, &other, DELIVERED]),
    )
    .await
    .assert_status(200);

    events
        .assert_dispatched_times::<MessageDelivered>(1)
        .assert_not_dispatched::<MessageBounced>()
        .assert_dispatched_times::<EventReceived>(1);
}

#[laravel::test]
async fn a_secret_that_decodes_to_fewer_than_24_bytes_answers_500() {
    // 16 bytes.
    let short = "whsec_AAAAAAAAAAAAAAAAAAAAAA==";
    let app = app(&[("TENEO_WEBHOOK_SECRET", short)]);

    app.scope(async || {
        let events = event::fake();
        deliver(&app, PATH, SECRET, &batch("bat_short", &[TEST]))
            .await
            .assert_status(500);
        events.assert_nothing_dispatched();
    })
    .await;
}

#[test]
fn the_dedupe_lifetime_is_configurable() {
    use std::time::Duration;
    use teneo_laravel::{DEFAULT_DEDUPE_TTL, WebhookConfig};

    let ttl = |vars: &[(&str, &str)]| {
        WebhookConfig::from_env(&laravel::config::Env::from_iter(vars.iter().copied())).dedupe_ttl
    };

    assert_eq!(DEFAULT_DEDUPE_TTL.as_secs(), 518_400);
    assert_eq!(ttl(&[]), Duration::from_hours(144));
    assert_eq!(
        ttl(&[("TENEO_WEBHOOK_DEDUPE_TTL", "3600")]),
        Duration::from_secs(3600)
    );
    // Nonsense and zero fall back to the default.
    for value in ["0", "abc", "-5", ""] {
        assert_eq!(
            ttl(&[("TENEO_WEBHOOK_DEDUPE_TTL", value)]),
            DEFAULT_DEDUPE_TTL,
            "{value}"
        );
    }
}

#[laravel::test]
async fn a_short_lifetime_lets_a_retry_run_again() {
    let app = app(&[
        ("TENEO_WEBHOOK_SECRET", SECRET),
        ("TENEO_WEBHOOK_DEDUPE_TTL", "1"),
    ]);

    app.scope(async || {
        let events = event::fake();
        let body = batch("bat_ttl", &[TEST]);

        deliver(&app, PATH, SECRET, &body).await.assert_status(200);
        tokio::time::sleep(std::time::Duration::from_millis(2_100)).await;
        deliver(&app, PATH, SECRET, &body).await.assert_status(200);

        events.assert_dispatched_times::<WebhookTest>(2);
    })
    .await;
}
