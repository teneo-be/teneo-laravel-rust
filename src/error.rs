use std::error::Error as StdError;
use std::fmt;

/// A configuration problem, found when it is first needed.
///
/// A mailer is created on its first send, so a missing credential fails that send with this
/// error, and the message names the variable.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConfigError {
    /// `TENEO_USERNAME` is not set.
    MissingUsername,
    /// `TENEO_PASSWORD` is not set.
    MissingPassword,
    /// `TENEO_WEBHOOK_SECRET` is not set, so a webhook cannot be verified.
    MissingWebhookSecret,
    /// `TENEO_WEBHOOK_SECRET` is not a signing secret.
    InvalidWebhookSecret,
    /// A mailer that uses the `teneo` driver has settings of another type.
    InvalidMailerSettings(String),
    /// The SMTP transport could not be built.
    Smtp(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingUsername => f.write_str(
                "the Teneo mailer has no username; set `TENEO_USERNAME` to the login of your relay \
                 account, as the Relay accounts page of the console shows it",
            ),
            Self::MissingPassword => f.write_str(
                "the Teneo mailer has no password; set `TENEO_PASSWORD` to the password of your \
                 relay account",
            ),
            Self::MissingWebhookSecret => f.write_str(
                "the Teneo webhook has no signing secret; set `TENEO_WEBHOOK_SECRET` to the secret \
                 of the endpoint, as the console shows it",
            ),
            Self::InvalidWebhookSecret => f.write_str(
                "`TENEO_WEBHOOK_SECRET` is not a signing secret; it looks like `whsec_` followed by base64 text",
            ),
            Self::InvalidMailerSettings(name) => write!(
                f,
                "the mailer `{name}` uses the `teneo` driver but has settings of another type"
            ),
            Self::Smtp(message) => write!(f, "the Teneo mailer cannot be built: {message}"),
        }
    }
}

impl StdError for ConfigError {}
