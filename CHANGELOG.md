# Changelog

## 0.4.0

- Requires Laravel Rust 0.6 (`laravel-rust` 0.6) and `smtp-for-laravel` 0.4. Applications on Laravel Rust 0.4 stay on teneo-laravel 0.3.0. There is no release for Laravel Rust 0.5.

## 0.3.0

- Requires Laravel Rust 0.4 (`laravel-rust` 0.4) and `smtp-for-laravel` 0.3. Applications on Laravel Rust 0.3 stay on teneo-laravel 0.2.0.

## 0.2.0

- Requires Laravel Rust 0.3 (`laravel-rust` 0.3) and `smtp-for-laravel` 0.2. Applications on Laravel Rust 0.1 stay on teneo-laravel 0.1.0.

## 0.1.0

- First release: the Teneo provider package for Laravel Rust.
- The `teneo` mailer, a preset over `smtp-for-laravel`: `tlsrelay.teneo.be`, port 587, required STARTTLS. Credentials from `TENEO_USERNAME` and `TENEO_PASSWORD`.
- A webhook endpoint at `POST /teneo/webhook` when `TENEO_WEBHOOK_SECRET` is set. Standard Webhooks verification, with typed events for delivered, bounced, expired, complained and dropped messages and for the test event.
- Duplicate protection for retried batches, through the application's cache.
- `teneo_laravel::testing::sign` to sign a webhook in your own tests.
- One event that cannot be read never fails a batch. The envelope is read leniently and each element of `events` on its own. An element that does not decode becomes `UnknownEventReceived` with its raw JSON and the type. Only a body that is not a JSON object with an `events` array answers `400`. The limit of 1 to 100 events is no longer enforced here, the body size limit of the framework applies.
- Every listener error answers exactly `500` with a generic JSON body, whatever status the error carries, and is reported through the error reporting of the application.
- An event without a non-empty string `id` is dispatched through the unknown path with no duplicate protection. A second event with the same id in one batch is skipped.
- `TENEO_WEBHOOK_DEDUPE_TTL` sets how long a handled event id is remembered (518400 seconds by default).
- `signature::verify` and `signature::verify_at` take the header values as `&str` instead of the `HeaderMap` of the framework. A secret of fewer than 24 bytes is `bad_secret`.
- The public data types are `#[non_exhaustive]`. `Drop` is renamed `DropInfo`. `BatchInfo::id`, `EventReceived::id` and `event_type`, `UnknownEventReceived::id` and `event_type`, `Decoded::id` and `Decoded::event_type` are optional.
- The `teneo` mailer inherits `MAIL_TIMEOUT` and `MAIL_EHLO_DOMAIN` (else the host of `APP_URL`) from `smtp-for-laravel`. Host, port, STARTTLS and credentials stay fixed.
