//! The `teneo` mailer preset. No test connects to a server.

mod common;

use common::app;
use laravel::config::Env;
use laravel::config::mail::{Mail, MailerConfig};
use laravel::mail::{self, Message};
use smtp_for_laravel::{Encryption, Security};
use teneo_laravel::{ConfigError, TeneoMailer};

fn from(vars: &[(&str, &str)]) -> TeneoMailer {
    TeneoMailer::from_env(&Env::from_iter(vars.iter().copied()))
}

#[test]
fn the_preset_is_the_teneo_relay_with_required_starttls() {
    let smtp = from(&[("TENEO_USERNAME", "acme"), ("TENEO_PASSWORD", "secret")])
        .smtp()
        .unwrap();

    assert_eq!(smtp.host, "tlsrelay.teneo.be");
    assert_eq!(smtp.port, 587);
    assert_eq!(smtp.encryption, Encryption::StartTls);
    assert_eq!(smtp.security(), Security::StartTlsRequired);
    assert_eq!(smtp.username.as_deref(), Some("acme"));
    assert_eq!(smtp.password.as_deref(), Some("secret"));
}

#[test]
fn the_mail_variables_do_not_change_the_preset() {
    let smtp = from(&[
        ("TENEO_USERNAME", "acme"),
        ("TENEO_PASSWORD", "secret"),
        ("MAIL_HOST", "smtp.example.com"),
        ("MAIL_PORT", "25"),
        ("MAIL_ENCRYPTION", "none"),
    ])
    .smtp()
    .unwrap();

    assert_eq!(smtp.host, "tlsrelay.teneo.be");
    assert_eq!(smtp.port, 587);
    assert_eq!(smtp.security(), Security::StartTlsRequired);
}

#[test]
fn a_missing_username_names_the_variable() {
    let error = from(&[("TENEO_PASSWORD", "secret")]).smtp().unwrap_err();

    assert_eq!(error, ConfigError::MissingUsername);
    assert!(error.to_string().contains("TENEO_USERNAME"));
}

#[test]
fn a_missing_password_names_the_variable() {
    let error = from(&[("TENEO_USERNAME", "acme")]).smtp().unwrap_err();

    assert_eq!(error, ConfigError::MissingPassword);
    assert!(error.to_string().contains("TENEO_PASSWORD"));
}

#[test]
fn empty_credentials_count_as_missing() {
    let mailer = from(&[("TENEO_USERNAME", "  "), ("TENEO_PASSWORD", "")]);

    assert_eq!(mailer.smtp().unwrap_err(), ConfigError::MissingUsername);
}

#[test]
fn the_password_never_shows_in_debug_output() {
    let mailer = TeneoMailer::new("acme", "hunter2-password");

    assert!(!format!("{mailer:?}").contains("hunter2"));
    assert!(!format!("{:?}", mailer.smtp().unwrap()).contains("hunter2"));
}

#[test]
fn a_mailer_can_be_added_for_a_second_account() {
    let mut mail = Mail::default();
    mail.add_mailer("newsletter", TeneoMailer::new("news", "secret"));

    let config: MailerConfig = TeneoMailer::new("news", "secret").into();
    assert!(matches!(config, MailerConfig::Custom(_)));
}

#[laravel::test]
async fn sending_without_credentials_fails_with_a_clear_message() {
    let app = app(&[("MAIL_MAILER", "teneo")]);

    app.scope(async || {
        let error = mail::to("jane@example.com")
            .send(Message::new().subject("Hello").text("Hello"))
            .await
            .unwrap_err();

        assert!(format!("{error:#}").contains("TENEO_USERNAME"), "{error:#}");
    })
    .await;
}

#[laravel::test]
async fn sending_without_a_password_names_the_password() {
    let app = app(&[("MAIL_MAILER", "teneo"), ("TENEO_USERNAME", "acme")]);

    app.scope(async || {
        let error = mail::to("jane@example.com")
            .send(Message::new().subject("Hello").text("Hello"))
            .await
            .unwrap_err();

        assert!(format!("{error:#}").contains("TENEO_PASSWORD"), "{error:#}");
    })
    .await;
}
