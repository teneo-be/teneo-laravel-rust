use laravel::config::mail::{CustomMailer, MailerConfig};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::mail::{Drivers, MailerDefinition};
use smtp_for_laravel::SmtpTransport;

use crate::{ConfigError, DRIVER, TeneoConfig, TeneoMailer};

/// Registers the `teneo` mail driver and mailer, and the webhook endpoint.
///
/// ```no_run
/// use std::process::ExitCode;
///
/// use laravel::Application;
/// use teneo_laravel::TeneoServiceProvider;
///
/// fn main() -> ExitCode {
///     Application::configure()
///         .with_providers(|providers| {
///             providers.add(TeneoServiceProvider);
///         })
///         .run()
/// }
/// ```
///
/// The provider:
///
/// - reads the [`TeneoConfig`] section from the environment;
/// - adds a mailer named `teneo` that uses the `teneo` driver, with the credentials of
///   `TENEO_USERNAME` and `TENEO_PASSWORD`, so `MAIL_MAILER=teneo` sends all email through the
///   Teneo relay. It does not change the default mailer itself;
/// - registers `POST /teneo/webhook` when `TENEO_WEBHOOK_SECRET` is set. `TENEO_WEBHOOK_PATH`
///   changes the path.
///
/// Laravel creates a mailer's transport on its first send, so a missing username or password
/// fails that send with a [`ConfigError`] that names the variable, and is not found at start-up.
#[derive(Debug, Clone, Copy, Default)]
pub struct TeneoServiceProvider;

impl ServiceProvider for TeneoServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.set(TeneoConfig::from_env(env));
        config.mail.add_mailer(DRIVER, TeneoMailer::from_env(env));
    }

    fn register(&self, app: &mut Registrar) {
        register(app.mail());

        let webhooks = &app.config().section::<TeneoConfig>().webhooks;
        if webhooks.secret.is_some() {
            let path = webhooks.path.clone();
            app.routing().routes(move |route| {
                route.post(&path, crate::webhooks::handle);
            });
        }
    }
}

/// Registers only the `teneo` mail driver, for an application that configures everything else
/// itself.
pub fn register(drivers: &mut Drivers) {
    drivers.extend(DRIVER, async |_app, definition| {
        let smtp = mailer_settings(&definition)
            .and_then(|mailer| mailer.smtp())
            .map_err(|error| laravel::Error::new(500, error))?;

        SmtpTransport::new(smtp)
            .map_err(|error| laravel::Error::new(500, ConfigError::Smtp(error.to_string())))
    });
}

/// The mailer's settings, or empty settings for a mailer configured without them.
fn mailer_settings(definition: &MailerDefinition) -> Result<TeneoMailer, ConfigError> {
    if let MailerConfig::Custom(CustomMailer { settings: None, .. }) = definition.config() {
        return Ok(TeneoMailer::default());
    }

    definition
        .settings::<TeneoMailer>()
        .cloned()
        .map_err(|_| ConfigError::InvalidMailerSettings(definition.name().to_owned()))
}
