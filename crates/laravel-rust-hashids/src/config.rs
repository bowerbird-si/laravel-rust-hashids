//! The `hashids` config section: the default connection and the named connections.
//!
//! The keys follow PHP's `config/hashids.php`. An application changes the section in its config file
//! or in `Application::configure().with_config(..)`; the environment sets the default connection and
//! the `main` connection.

use std::collections::BTreeMap;

use laravel::config::Env;

use crate::Options;

/// The `hashids` section. PHP: `config/hashids.php`.
///
/// [`Default`](HashidsConfig::default) is PHP's shipped config without its `alternative` entry, whose
/// example values throw when used: one connection, `main`, with an empty salt, no minimum length and
/// the default alphabet.
///
/// ```
/// use laravel::config::Env;
/// use laravel_rust_hashids::{HashidsConfig, Options};
///
/// let mut config = HashidsConfig::default();
/// config.connection("invoices", Options::new().salt("my salt").min_length(10));
/// config.default = String::from("invoices");
/// assert_eq!(config.connection_names().collect::<Vec<_>>(), ["invoices", "main"]);
/// assert_eq!(config.connection_options("invoices"), Some(&Options::new().salt("my salt").min_length(10)));
/// assert_eq!(HashidsConfig::from_env(&Env::default()).default, "main");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct HashidsConfig {
    /// The default connection (`HASHIDS_CONNECTION`, default `main`). PHP: `default`.
    pub default: String,
    /// The named connections. PHP: `connections`. `main` is always present.
    pub connections: BTreeMap<String, Options>,
}

impl Default for HashidsConfig {
    fn default() -> Self {
        Self {
            default: String::from("main"),
            connections: BTreeMap::from([(String::from("main"), Options::default())]),
        }
    }
}

impl HashidsConfig {
    /// PHP's config as the environment sets it: `HASHIDS_CONNECTION` names the default connection,
    /// and `HASHIDS_SALT`, `HASHIDS_LENGTH` and `HASHIDS_ALPHABET` configure `main`. A variable that is
    /// missing or empty leaves its default; one that doesn't parse stops the application, with the
    /// variable named.
    #[must_use]
    pub fn from_env(env: &Env) -> Self {
        let mut config = Self::default();
        if let Some(default) = env.get::<String>("HASHIDS_CONNECTION") {
            config.default = default;
        }
        let main = config.connections.get_mut("main");
        if let Some(salt) = env.get::<String>("HASHIDS_SALT") {
            if let Some(main) = &main {
                main.salt = salt;
            }
        }
        if let Some(min_length) = env.get::<usize>("HASHIDS_LENGTH") {
            if let Some(main) = &main {
                main.min_length = min_length;
            }
        }
        if let Some(alphabet) = env.get::<String>("HASHIDS_ALPHABET") {
            if let Some(main) = &main {
                main.alphabet = alphabet;
            }
        }
        config
    }

    /// Adds a connection, or replaces one with that name. PHP: an entry under `connections`.
    pub fn connection(&mut self, name: impl Into<String>, options: Options) -> &mut Self {
        self.connections.insert(name.into(), options);
        self
    }

    /// A connection's settings, or `None` when no connection has that name.
    #[must_use]
    pub fn connection_options(&self, name: &str) -> Option<&Options> {
        self.connections.get(name)
    }

    /// Every connection's name, in alphabetical order.
    pub fn connection_names(&self) -> impl Iterator<Item = &str> {
        self.connections.keys().map(String::as_str)
    }
}
