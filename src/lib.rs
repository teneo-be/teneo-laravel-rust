//! The Teneo provider package for [Laravel Rust](https://docs.rs/laravel-rust): send email
//! through the Teneo SMTP relay and receive verified delivery events.
//!
//! This crate is not affiliated with or endorsed by Laravel.
//!
//! Add the [service provider](TeneoServiceProvider):
//!
//! ```no_run
//! use std::process::ExitCode;
//!
//! use laravel::Application;
//! use teneo_laravel::TeneoServiceProvider;
//!
//! fn main() -> ExitCode {
//!     Application::configure()
//!         .with_providers(|providers| {
//!             providers.add(TeneoServiceProvider);
//!         })
//!         .run()
//! }
//! ```
//!
//! Then set the variables of the `teneo` mailer and send email as usual:
//!
//! ```ini
//! MAIL_MAILER=teneo
//! TENEO_USERNAME=...
//! TENEO_PASSWORD=...
//! ```
//!
//! ```no_run
//! use laravel::mail::{self, Message};
//!
//! # async fn example() -> laravel::Result<()> {
//! mail::to("jane@example.com")
//!     .send(Message::new().subject("Welcome").text("Thanks for signing up."))
//!     .await?;
//! # Ok(()) }
//! ```
//!
//! Set `TENEO_WEBHOOK_SECRET` and the [webhook endpoint][webhooks] receives the delivery
//! [events]. The [README](https://github.com/teneo-be/teneo-laravel-rust#readme) is the
//! guide.

mod config;
mod data;
mod error;
pub mod events;
mod provider;
pub mod signature;
pub mod testing;
pub mod webhooks;

pub use config::{
    DEFAULT_DEDUPE_TTL, DEFAULT_TOLERANCE, DEFAULT_WEBHOOK_PATH, DRIVER, HOST, PORT, TeneoConfig,
    TeneoMailer, WebhookConfig,
};
pub use data::{Bounce, Complaint, Delivery, DropInfo, Extra, Message};
pub use error::ConfigError;
pub use provider::{TeneoServiceProvider, register};
pub use signature::Refusal;

/// Compiles the README examples as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;
