use std::fmt;
use std::time::Duration;

use laravel::config::Env;
use laravel::config::mail::MailerConfig;
use smtp_for_laravel::{Encryption, SmtpMailer};

use crate::ConfigError;

/// The name of the mail driver, and of the mailer the service provider adds.
pub const DRIVER: &str = "teneo";

/// The host of the Teneo relay. It is fixed.
pub const HOST: &str = "tlsrelay.teneo.be";

/// The port of the Teneo relay. It is fixed. Port 587 uses STARTTLS.
pub const PORT: u16 = 587;

/// The default path of the webhook endpoint.
pub const DEFAULT_WEBHOOK_PATH: &str = "/teneo/webhook";

/// The default tolerance for the signed timestamp.
pub const DEFAULT_TOLERANCE: Duration = Duration::from_secs(300);

/// The `teneo` config section: the webhook endpoint.
///
/// The [service provider](crate::TeneoServiceProvider) reads it from the environment with
/// [`from_env`](Self::from_env). The mailer has its own settings, in [`TeneoMailer`].
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct TeneoConfig {
    /// The webhook endpoint.
    pub webhooks: WebhookConfig,
}

impl TeneoConfig {
    /// Reads the section from the environment, starting from its defaults.
    #[must_use]
    pub fn from_env(env: &Env) -> Self {
        Self {
            webhooks: WebhookConfig::from_env(env),
        }
    }
}

/// The webhook endpoint's settings.
///
/// | Field | Variable | Default |
/// | --- | --- | --- |
/// | `secret` | `TENEO_WEBHOOK_SECRET` | None: the route is not registered |
/// | `path` | `TENEO_WEBHOOK_PATH` | `/teneo/webhook` |
/// | `tolerance` | `TENEO_WEBHOOK_TOLERANCE`, in seconds | 300 seconds |
/// | `dedupe` | `TENEO_WEBHOOK_DEDUPE` | `true` |
#[derive(Clone)]
#[non_exhaustive]
pub struct WebhookConfig {
    /// The endpoint's signing secret, including its `whsec_` prefix.
    pub secret: Option<String>,
    /// The path of the route the service provider registers.
    pub path: String,
    /// How far the signed timestamp may be from the current time, in either direction.
    pub tolerance: Duration,
    /// Whether event ids that were handled are remembered in the cache, so a retried batch does
    /// not dispatch an event twice.
    pub dedupe: bool,
}

impl Default for WebhookConfig {
    fn default() -> Self {
        Self {
            secret: None,
            path: DEFAULT_WEBHOOK_PATH.to_owned(),
            tolerance: DEFAULT_TOLERANCE,
            dedupe: true,
        }
    }
}

impl WebhookConfig {
    /// Reads the settings from the environment, starting from their defaults. Empty values
    /// count as not set.
    #[must_use]
    pub fn from_env(env: &Env) -> Self {
        let defaults = Self::default();
        Self {
            secret: text(env, "TENEO_WEBHOOK_SECRET"),
            path: text(env, "TENEO_WEBHOOK_PATH")
                .map_or(defaults.path, |path| format!("/{}", path.trim_matches('/'))),
            tolerance: env
                .get::<u64>("TENEO_WEBHOOK_TOLERANCE")
                .map_or(defaults.tolerance, Duration::from_secs),
            dedupe: env
                .get::<bool>("TENEO_WEBHOOK_DEDUPE")
                .unwrap_or(defaults.dedupe),
        }
    }
}

impl fmt::Debug for WebhookConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebhookConfig")
            .field("secret", &self.secret.as_ref().map(|_| "[redacted]"))
            .field("path", &self.path)
            .field("tolerance", &self.tolerance)
            .field("dedupe", &self.dedupe)
            .finish()
    }
}

/// The settings of a mailer that sends through Teneo: the login of a relay account.
///
/// The host, the port and the encryption are fixed: `tlsrelay.teneo.be`, port 587, STARTTLS
/// required. Add a mailer for a second relay account with
/// [`Mail::add_mailer`](laravel::config::mail::Mail::add_mailer):
///
/// ```
/// use laravel::config::mail::Mail;
/// use teneo_laravel::TeneoMailer;
///
/// let mut mail = Mail::default();
/// mail.add_mailer("newsletter", TeneoMailer::new("newsletter-login", "secret"));
/// ```
#[derive(Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TeneoMailer {
    /// The login of the relay account, as the Relay accounts page of the console shows it.
    pub username: Option<String>,
    /// The password of the relay account. It is never shown in `Debug` output or in errors.
    pub password: Option<String>,
}

impl TeneoMailer {
    /// A mailer for a relay account.
    #[must_use]
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            username: Some(username.into()),
            password: Some(password.into()),
        }
    }

    /// Reads `TENEO_USERNAME` and `TENEO_PASSWORD`, for the `teneo` mailer that the service
    /// provider adds. Empty values count as not set.
    #[must_use]
    pub fn from_env(env: &Env) -> Self {
        Self {
            username: text(env, "TENEO_USERNAME"),
            // A password is taken as it is: spaces at either end can be part of it.
            password: env
                .get::<String>("TENEO_PASSWORD")
                .filter(|password| !password.is_empty()),
        }
    }

    /// The SMTP settings of this mailer: the Teneo relay, with the credentials.
    ///
    /// # Errors
    ///
    /// Fails when the username or the password is missing. The message names the variable.
    pub fn smtp(&self) -> Result<SmtpMailer, ConfigError> {
        let username = self
            .username
            .as_deref()
            .filter(|username| !username.is_empty())
            .ok_or(ConfigError::MissingUsername)?;
        let password = self
            .password
            .as_deref()
            .filter(|password| !password.is_empty())
            .ok_or(ConfigError::MissingPassword)?;

        Ok(SmtpMailer::new(HOST)
            .port(PORT)
            .encryption(Encryption::StartTls)
            .credentials(username, password))
    }
}

impl fmt::Debug for TeneoMailer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TeneoMailer")
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

impl From<TeneoMailer> for MailerConfig {
    fn from(mailer: TeneoMailer) -> Self {
        MailerConfig::custom(DRIVER).settings(mailer).into()
    }
}

/// A variable's trimmed value, or `None` when it is unset or empty.
fn text(env: &Env, key: &str) -> Option<String> {
    env.get::<String>(key)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}
