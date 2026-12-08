//! The service provider. PHP: `Vinkla\Hashids\HashidsServiceProvider`.

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

use crate::{HashidsConfig, HashidsManager};

/// Registers the `hashids` config section, the `HashidsManager` and the default connection.
///
/// PHP: `Vinkla\Hashids\HashidsServiceProvider`, which Laravel registers through Composer's
/// `extra.laravel.providers`. Laravel for Rust has no package discovery, so the application adds the
/// provider itself:
///
/// ```
/// use laravel::Application;
/// use laravel_rust_hashids::{HashidsServiceProvider, Options};
///
/// let _builder = Application::configure()
///     .with_providers(|providers| {
///         providers.add(HashidsServiceProvider::new());
///     })
///     .with_config(|config, _| {
///         config
///             .section_mut::<laravel_rust_hashids::HashidsConfig>()
///             .connection("invoices", Options::new().salt("my salt").min_length(10));
///     });
/// ```
///
/// Three services become available: `HashidsManager` as a singleton (PHP: the `hashids` binding),
/// `Hashids` as a singleton holding the default connection (PHP: the `hashids.connection` binding),
/// and the [facade functions](crate) (PHP: the `Hashids` facade). A handler takes either with
/// `Inject`. When the application boots, every connection is built, so a connection with invalid
/// settings stops the application before it serves a request. So does a `HASHIDS_*` variable that is
/// set to bytes which aren't valid UTF-8: it can't be read as text, and a salt that can't be read
/// must not fall back to none. The error names the variable, not its bytes.
///
/// PHP also binds a factory, `hashids.factory`; here [`Options::build`](crate::Options::build) is the
/// factory.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct HashidsServiceProvider {}

impl HashidsServiceProvider {
    /// The provider.
    #[must_use]
    pub fn new() -> Self {
        Self {}
    }
}

impl ServiceProvider for HashidsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.set(HashidsConfig::from_env(env));
    }

    fn register(&self, app: &mut Registrar) {
        app.singleton(|app: Container| async move {
            refuse_unreadable_environment()?;
            Ok(HashidsManager::new(app.config().section::<HashidsConfig>())?)
        });
        app.singleton(|app: Container| async move {
            let manager = app.resolve::<HashidsManager>().await?;
            Ok(manager.default_connection().clone())
        });
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        // Building the manager builds every connection: a bad one fails here, at boot.
        app.resolve::<HashidsManager>().await?;
        Ok(())
    }
}

/// The variables the section reads from the environment.
const VARIABLES: [&str; 4] = [
    "HASHIDS_CONNECTION",
    "HASHIDS_SALT",
    "HASHIDS_LENGTH",
    "HASHIDS_ALPHABET",
];

/// Stops the application when one of `VARIABLES` is set to bytes that aren't valid UTF-8.
///
/// The application's [`Env`] holds text, so it leaves such a variable out, and the setting takes its
/// default without a word. For a salt that default is none: every id would encode unsalted. The
/// error names the variable, never its bytes.
fn refuse_unreadable_environment() -> laravel::Result<()> {
    for key in VARIABLES {
        let unreadable = std::env::var_os(key).is_some_and(|value| value.to_str().is_none());
        if unreadable {
            return Err(laravel::Error::msg(format!(
                "`{key}` is set to bytes that aren't valid UTF-8"
            )));
        }
    }
    Ok(())
}
