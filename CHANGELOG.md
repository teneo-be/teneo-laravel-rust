# Changelog

## 0.1.0

- First release: the Teneo provider package for Laravel Rust.
- The `teneo` mailer, a preset over `smtp-for-laravel`: `tlsrelay.teneo.be`, port 587, required STARTTLS. Credentials from `TENEO_USERNAME` and `TENEO_PASSWORD`.
- A webhook endpoint at `POST /teneo/webhook` when `TENEO_WEBHOOK_SECRET` is set. Standard Webhooks verification, with typed events for delivered, bounced, expired, complained and dropped messages and for the test event.
- Duplicate protection for retried batches, through the application's cache.
- `teneo_laravel::testing::sign` to sign a webhook in your own tests.
