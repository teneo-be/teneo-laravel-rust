# Teneo for Laravel Rust

The [Teneo](https://www.teneo.be/?utm_source=github&utm_medium=readme&utm_campaign=teneo-laravel) provider package for [Laravel Rust](https://docs.rs/laravel-rust). It sends email through the Teneo SMTP relay, and it receives what happened to each message in your application, verified, in real-time.

Not affiliated with or endorsed by Laravel. Laravel is a trademark of Laravel Holdings Inc.

## Install

```shell
cargo add teneo-laravel
```

Register the service provider:

```rust,no_run
use std::process::ExitCode;

use laravel::Application;
use teneo_laravel::TeneoServiceProvider;

fn main() -> ExitCode {
    Application::configure()
        .with_providers(|providers| {
            providers.add(TeneoServiceProvider);
        })
        .run()
}
```

You need a Teneo relay account. The free plan is enough to try it: [sign up here](https://console.teneo.be/signup?utm_source=github&utm_medium=readme&utm_campaign=teneo-laravel).

## Send email

Set the mailer in `.env`:

```ini
MAIL_MAILER=teneo
TENEO_USERNAME=your relay account login
TENEO_PASSWORD=your relay account password
```

`TENEO_USERNAME` is the login of the relay account, as shown on the Relay accounts page of the console. The password is the one of that account.

Then send email as usual:

```rust,no_run
use laravel::mail::{self, Message};

# async fn example() -> laravel::Result<()> {
mail::to("jane@example.com")
    .send(Message::new().subject("Welcome").text("Thanks for signing up."))
    .await?;
# Ok(()) }
```

The `teneo` mailer is a preset over [`smtp-for-laravel`](https://crates.io/crates/smtp-for-laravel). The host is `tlsrelay.teneo.be`, the port is 587, and STARTTLS is required. These are fixed: no `MAIL_*` variable changes them or the credentials (`MAIL_HOST`, `MAIL_PORT`, `MAIL_ENCRYPTION`, `MAIL_USERNAME` and `MAIL_PASSWORD` have no effect), and a password never crosses the network in clear. Two settings that do not choose the server are inherited, the way `smtp-for-laravel` reads them: `MAIL_TIMEOUT` (seconds for a whole send) and the name given in `EHLO`, which is `MAIL_EHLO_DOMAIN`, else the host of `APP_URL`.

An error from the SMTP transport may advise you to change `MAIL_ENCRYPTION` or `MAIL_HOST`. Those hints are written for the general `smtp` mailer and do not apply to the `teneo` mailer, where both are fixed.

A missing `TENEO_USERNAME` or `TENEO_PASSWORD` fails the first send with an error that names the variable. The provider adds a mailer named `teneo` and does not change the default mailer.

For a second relay account, add a mailer with its own credentials:

```rust
use laravel::config::mail::Mail;
use teneo_laravel::TeneoMailer;

let mut mail = Mail::default();
mail.add_mailer("newsletter", TeneoMailer::new("newsletter login", "secret"));
```

Use it with `mail::mailer("newsletter")`.

## Receive delivery events

Teneo can call your application for every message: delivered, bounced, expired, complained about, or dropped by one of your own Flow Protector rules. The events arrive in real-time. This crate verifies each request and turns each event into a typed Laravel event.

1. In the console, create a webhook endpoint with the URL of your application and the path `/teneo/webhook`, for example `https://app.example.com/teneo/webhook`. The format is described in the [webhook documentation](https://console.teneo.be/docs/webhooks).
2. Copy the secret of the endpoint (it starts with `whsec_`) into `.env`:

```ini
TENEO_WEBHOOK_SECRET=whsec_...
```

The route `POST /teneo/webhook` is registered when `TENEO_WEBHOOK_SECRET` is set, and not before. Press "Send test event" in the console to see a `WebhookTest` arrive.

| Setting | Variable | Default |
| --- | --- | --- |
| signing secret | `TENEO_WEBHOOK_SECRET` | none: no route is registered |
| path | `TENEO_WEBHOOK_PATH` | `/teneo/webhook` |
| timestamp tolerance | `TENEO_WEBHOOK_TOLERANCE`, in seconds | 300 |
| duplicate protection | `TENEO_WEBHOOK_DEDUPE` | `true` |
| how long an event id is remembered | `TENEO_WEBHOOK_DEDUPE_TTL`, in seconds | 518400 (6 days) |

### Stop sending to an address that bounced

The first listener most applications need. `bounce.suppress` is one boolean that says to stop sending to this address. Teneo sets it for the categories `bad-mailbox`, `bad-domain` and `inactive-mailbox`.

```rust
use laravel::event::{Event, listener};
use teneo_laravel::events::MessageBounced;

#[listener]
pub async fn stop_sending(event: Event<MessageBounced>) -> laravel::Result<()> {
    if event.should_suppress() {
        let address = event.message.to.as_deref().unwrap_or_default();
        // Mark `address` as unreachable in your database...
        # let _ = address;
    }

    Ok(())
}
```

### The events

| Event | Teneo type | Data |
| --- | --- | --- |
| `MessageDelivered` | `message.delivered` | `message`, `delivery` |
| `MessageBounced` | `message.bounced` | `message`, `delivery`, `bounce` |
| `MessageExpired` | `message.expired` | `message`, `delivery`, `bounce` |
| `MessageComplained` | `message.complained` | `message`, `complaint` |
| `MessageDropped` | `message.dropped` | `message`, `drop` |
| `WebhookTest` | `webhook.test` | `endpoint_id` |
| `EventReceived` | every event | the type and the raw JSON |
| `UnknownEventReceived` | a type this version does not know | the type and the raw JSON |

Teneo sends a batch of 1 to 100 events in one request. The crate dispatches one Laravel event per Teneo event, in order. The typed event comes first, then `EventReceived`.

Every event has `id`, `timestamp`, the `batch` it arrived in, and `raw`, the whole event as JSON. Fields this version does not know are kept in `extra` on the data types and in `raw`; they are never an error. A field that may be missing is an `Option`. The data types (`Message`, `Delivery`, `Bounce`, `Complaint`, `DropInfo`) can grow in a later version, so match them with `..` and build them with `Default`.

One event that cannot be read never fails the batch. After the signature is verified, the envelope is read leniently (the batch `id`, `version`, `account` and `sent_at` are optional strings, and anything else is `None`), and each element of `events` is decoded on its own. When an element does not decode into the typed event of its type, because a field has the wrong type or the element has no usable `id` or is no object at all, you get `UnknownEventReceived` and `EventReceived` with the raw JSON and the type, if it has a string type, and the answer is still `200`. A number given as text for `smtp_code`, and `null` for an optional field, are accepted. Nothing else is guessed. A string with a lone surrogate escape is kept with U+FFFD in its place.

- `Bounce`: `category` is the name of the bounce category, such as `bad-mailbox`, `quota-issues` or `spam-related`. `permanent` is `true` for a bounce and `false` for an expiry, where Teneo gave up. `suppress` says to stop sending. `MessageBounced` and `MessageExpired` have `should_suppress()`.
- `MessageDropped`: the message was never sent. `drop.reason` is `recipient_blocked`, `recipient_domain_blocked` or `sender_not_registered`, and `drop.detail` is the same in plain text.
- `MessageComplained`: the report has no recipient address. Match it to your message with `message.message_id`.
- `message.from` is the envelope sender.

### Answers, duplicates and retries

| Situation | Answer |
| --- | --- |
| every listener succeeded | `200` |
| the signature is not good | `401`, with a `reason` such as `signature_mismatch` |
| the signature is good, but the body is not a JSON object with an `events` array | `400` |
| a listener failed, with any error | `500` with a generic body, and Teneo sends the whole batch again |
| `TENEO_WEBHOOK_SECRET` is not set, or is not a secret of at least 24 bytes | `500` |

A listener error always answers exactly `500`, whatever status the error carries. The sender never reads the error of your application, and a `200` or a `410` from a listener can never lose an event or switch your endpoint off. The error is reported through the error reporting of the application.

Teneo retries a batch with the same event ids. Event ids are unique for ever by contract, so this crate remembers the ids of the events it has handled in the cache of the application and skips them when the batch comes again. An event is marked handled only when all its listeners succeeded. The first failing listener stops the batch. So if the fifth event of a batch fails, the retry runs the fifth event and the ones after it, and not the first four again. The typed listener of an event can run again when a later listener of the same event, for example an `EventReceived` listener, fails.

- An event without an `id` that is a non-empty string cannot be recognised. It is dispatched as `UnknownEventReceived`, every time, with no duplicate protection.
- When two events in one batch have the same id, the second is skipped as a duplicate.

The protection costs one cache entry per event, kept for `TENEO_WEBHOOK_DEDUPE_TTL` seconds (6 days by default). It uses the cache store your application is configured with (`CACHE_STORE`). The default `memory` store lives in one process and is emptied by a restart, so use `database` or `redis` in production, and always when you run more than one process or server. If you send large volumes, size the cache for it, shorten the lifetime, or turn the protection off.

If the cache cannot be read or written, the event is dispatched anyway: the worst case is a duplicate, never a lost event. Two requests for the same batch at the same moment can still both dispatch an event. Write listeners that can run twice without harm, and turn the protection off with `TENEO_WEBHOOK_DEDUPE=false` if you keep your own record.

### Your own route and your own checks

`TENEO_WEBHOOK_PATH` moves the route. To serve the handler somewhere else as well, add it to your routes. Register it without the `web` middleware group, whose CSRF check rejects webhook requests:

```rust
use laravel::routing::Router;

fn routes(route: &mut Router) {
    route.post("/hooks/teneo", teneo_laravel::webhooks::handle);
}
```

`teneo_laravel::webhooks::verify(&headers, &body)` checks a request with the configured secret and tolerance. `teneo_laravel::signature::verify(id, timestamp, signature, body, secret, tolerance)` takes the three header values as text, with the secret and the tolerance as arguments. Both return a typed `Refusal` with a `reason()` code: `missing_header`, `malformed_timestamp`, `malformed_signature`, `timestamp_out_of_tolerance`, `signature_mismatch`, `bad_secret` or `bad_body`.

### How verification works

The scheme is [Standard Webhooks](https://www.standardwebhooks.com). Each request has the headers `webhook-id`, `webhook-timestamp` (unix seconds) and `webhook-signature`. The signature is `v1,` and the base64 HMAC-SHA256 of `<id>.<timestamp>.<raw body>`. The key is the base64-decoded part of the secret after `whsec_`, and it must be at least 24 bytes, the minimum of the standard. The header can hold several signatures separated by a space, which Teneo does while a secret is being replaced, and one match is enough. The comparison is constant-time, and a timestamp further from the clock than the tolerance, in either direction, is refused.

## Testing your application

`teneo_laravel::testing::sign(secret, id, timestamp, body)` returns the `webhook-signature` value, so a test can post a signed webhook to your route:

```rust,no_run
use laravel::testing::prelude::*;
use teneo_laravel::testing::sign;

# async fn example(app: Application) {
let body = r#"{"id":"bat_1","version":"2026-11-01","account":"ACME","sent_at":"2026-12-02T08:00:00Z","events":[{"id":"evt_1","type":"webhook.test","timestamp":"2026-12-02T08:00:00Z","data":{"endpoint_id":"we_1"}}]}"#;
let now = i64::try_from(
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs(),
)
.unwrap();

app.post("/teneo/webhook")
    .header("webhook-id", "bat_1")
    .header("webhook-timestamp", now.to_string())
    .header("webhook-signature", sign("whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw", "bat_1", now, body))
    .body(body)
    .await
    .assert_status(200);
# }
```

The timestamp of the headers is the current time, because the endpoint refuses a timestamp outside the tolerance (the time inside the body does not matter). Set `TENEO_WEBHOOK_SECRET` to the same secret in the test environment, and use `event::fake()` to assert on the events.

## What it does not do

- No API client yet. Sending is SMTP, receiving is the webhook.
- No inbound mail and no templates.
- Teneo does not track opens or clicks, so there are no such events.
- Bounces that come back by mail after the receiving server accepted a message do not reach Teneo, so they are not events.

## Using it without the provider

`teneo_laravel::register(app.mail())` registers only the `teneo` driver, for an application that configures its mailers itself.

## Maintained by Teneo

This crate is maintained by [Teneo](https://www.teneo.be/?utm_source=github&utm_medium=readme&utm_campaign=teneo-laravel), an SMTP relay with dedicated IPs. Issues and pull requests are welcome. To try it, [create a relay account](https://console.teneo.be/signup?utm_source=github&utm_medium=readme&utm_campaign=teneo-laravel).

## License

MIT.
