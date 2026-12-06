//! The manager: every configured connection, built once. PHP: `Vinkla\Hashids\HashidsManager`.

use std::{collections::BTreeMap, fmt};

use laravel_rust_hashids_core::{ConfigError, Error, Hashids, Number};

use crate::HashidsConfig;

/// Every configured connection, built once from the final configuration.
///
/// PHP: `Vinkla\Hashids\HashidsManager`, which extends Laravel Manager's `AbstractManager`. PHP builds
/// a connection the first time it's asked for and keeps it; here all of them are built at boot, so a
/// mistake in any connection stops the application before it serves a request.
///
/// A manager is immutable and can be shared between threads.
#[derive(Clone)]
pub struct HashidsManager {
    default: String,
    connections: BTreeMap<String, Hashids>,
}

impl HashidsManager {
    /// Builds every connection and checks that the default one exists. PHP: `new HashidsManager(..)`
    /// followed by the first `connection()`.
    ///
    /// # Errors
    ///
    /// [`ManagerError::NotConfigured`] when the default connection isn't configured,
    /// [`ManagerError::EmptyName`] for a connection with an empty name, and
    /// [`ManagerError::InvalidConnection`] when a connection's settings are rejected.
    pub fn new(config: &HashidsConfig) -> Result<Self, ManagerError> {
        let mut connections = BTreeMap::new();
        for (name, options) in &config.connections {
            if name.is_empty() {
                return Err(ManagerError::EmptyName);
            }
            let hashids = options
                .build()
                .map_err(|source| ManagerError::InvalidConnection {
                    name: name.clone(),
                    source,
                })?;
            connections.insert(name.clone(), hashids);
        }
        let default = config.default.clone();
        if !connections.contains_key(&default) {
            return Err(ManagerError::NotConfigured { name: default });
        }
        Ok(Self { default, connections })
    }

    /// A named connection. PHP: `connection($name)`. An empty name is the default connection, as in
    /// PHP; `'0'` is a connection name where PHP reads it as the default.
    ///
    /// # Errors
    ///
    /// [`ManagerError::NotConfigured`] when no connection has that name.
    pub fn connection(&self, name: &str) -> Result<&Hashids, ManagerError> {
        let name = if name.is_empty() { &self.default } else { name };
        self.connections
            .get(name)
            .ok_or_else(|| ManagerError::NotConfigured {
                name: name.to_owned(),
            })
    }

    /// The default connection. PHP: `connection()` with no argument. It always exists.
    #[must_use]
    pub fn default_connection(&self) -> &Hashids {
        &self.connections[&self.default]
    }

    /// The default connection's name. PHP: `getDefaultConnection()`.
    #[must_use]
    pub fn default_name(&self) -> &str {
        &self.default
    }

    /// Every connection's name, in alphabetical order. PHP: `getConnections()` gives the instances
    /// built so far.
    pub fn connection_names(&self) -> impl Iterator<Item = &str> {
        self.connections.keys().map(String::as_str)
    }

    /// Encodes numbers with the default connection. PHP: `$manager->encode(..)`.
    ///
    /// # Errors
    ///
    /// What [`Hashids::encode`] returns.
    pub fn encode<N: Number>(&self, numbers: &[N]) -> Result<String, Error> {
        self.default_connection().encode(numbers)
    }

    /// Encodes one number with the default connection. PHP: `$manager->encode($number)`.
    ///
    /// # Errors
    ///
    /// What [`Hashids::encode_one`] returns.
    pub fn encode_one<N: Number>(&self, number: N) -> Result<String, Error> {
        self.default_connection().encode_one(number)
    }

    /// Decodes a hash with the default connection. PHP: `$manager->decode($hash)`.
    ///
    /// # Errors
    ///
    /// What [`Hashids::decode`] returns.
    pub fn decode(&self, hash: &str) -> Result<Vec<u64>, Error> {
        self.default_connection().decode(hash)
    }

    /// Decodes a hash of one number with the default connection.
    ///
    /// # Errors
    ///
    /// What [`Hashids::decode_one`] returns.
    pub fn decode_one<N: Number>(&self, hash: &str) -> Result<N, Error> {
        self.default_connection().decode_one(hash)
    }

    /// Encodes hex with the default connection. PHP: `$manager->encodeHex($hex)`.
    ///
    /// # Errors
    ///
    /// What [`Hashids::encode_hex`] returns.
    pub fn encode_hex(&self, hex: &str) -> Result<String, Error> {
        self.default_connection().encode_hex(hex)
    }

    /// Decodes a hash of hex with the default connection. PHP: `$manager->decodeHex($hash)`.
    ///
    /// # Errors
    ///
    /// What [`Hashids::decode_hex`] returns.
    pub fn decode_hex(&self, hash: &str) -> Result<String, Error> {
        self.default_connection().decode_hex(hash)
    }
}

impl fmt::Debug for HashidsManager {
    /// Prints the connection names and hides their settings, which hold salts.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HashidsManager")
            .field("default", &self.default)
            .field("connections", &self.connections.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Why a manager couldn't be built, or a connection doesn't exist.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ManagerError {
    /// No connection has that name. PHP: `InvalidArgumentException` with "Connection \[x\] not configured.".
    #[non_exhaustive]
    NotConfigured {
        /// The name that was asked for.
        name: String,
    },
    /// A connection is configured under an empty name, which `connection("")` reads as the default.
    EmptyName,
    /// A connection's settings were rejected when the connection was built.
    #[non_exhaustive]
    InvalidConnection {
        /// The connection's name.
        name: String,
        /// Why its settings were rejected.
        source: ConfigError,
    },
}

impl fmt::Display for ManagerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConfigured { name } => write!(f, "hashids connection `{name}` isn't configured"),
            Self::EmptyName => f.write_str("a hashids connection has an empty name"),
            Self::InvalidConnection { name, source } => {
                write!(f, "hashids connection `{name}` is invalid: {source}")
            }
        }
    }
}

impl std::error::Error for ManagerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidConnection { source, .. } => Some(source),
            _ => None,
        }
    }
}
