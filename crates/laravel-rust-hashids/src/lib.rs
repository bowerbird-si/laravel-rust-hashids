//! A Laravel for Rust bridge for Hashids: named connections, a manager and facade functions, on the
//! algorithm of PHP's `hashids/hashids`. Port of [`vinkla/hashids`] 14.0.0 (MIT). Community package, not
//! affiliated with Laravel.
//!
//! [`vinkla/hashids`]: https://github.com/vinkla/laravel-hashids
//!
//! **Hashids is obfuscation, not encryption.** A handful of hashes is enough to recover the alphabet,
//! and a hash made with another salt can decode to other numbers instead of failing. A hash check
//! isn't authentication, and a decode's running time varies with the salt. Use it to hide sequence
//! numbers in URLs, and authorize a decoded id as you would any other input.
//!
//! # Install
//!
//! Until the first release, use the repository:
//! `laravel-rust-hashids = { git = "https://github.com/bowerbird-si/laravel-rust-hashids" }`. After it:
//!
//! ```sh
//! cargo add laravel-rust-hashids
//! ```
//!
//! Register the provider and add connections in your application builder:
//!
//! ```
//! use laravel::Application;
//! use laravel_rust_hashids::{HashidsConfig, HashidsServiceProvider, Options};
//!
//! let _builder = Application::configure()
//!     .with_providers(|providers| {
//!         providers.add(HashidsServiceProvider::new());
//!     })
//!     .with_config(|config, _| {
//!         config
//!             .section_mut::<HashidsConfig>()
//!             .connection("invoices", Options::new().salt("my salt").min_length(10));
//!     });
//! ```
//!
//! The environment sets the default connection (`HASHIDS_CONNECTION`) and the `main` connection
//! (`HASHIDS_SALT`, `HASHIDS_LENGTH`, `HASHIDS_ALPHABET`). Without any of them, `main` has PHP's
//! defaults: no salt, no minimum length, the default alphabet. **Set a salt**: without one, anyone
//! can decode every id.
//!
//! # Use it
//!
//! The [facade functions](#functions) do what PHP's `Hashids` facade does. They run in the
//! application's scope, so call them in a handler, a command or a queued job. Without
//! `HashidsServiceProvider` each is a `500`, and outside the application they panic:
//!
//! ```no_run
//! use laravel::routing::Params;
//! use laravel_rust_hashids as hashids;
//!
//! // A hash that fails the connection's checks is a 404, never a 500.
//! async fn show(Params(user): Params<String>) -> laravel::Result<String> {
//!     let id: i64 = hashids::decode_one(&user).await?;
//!     // Look the user up with `id`, and authorize it as any other input.
//!     hashids::encode_one(id).await
//! }
//! ```
//!
//! `decode`, `decode_one` and `decode_hex` turn every decoding error into `404 Not Found`, without a
//! message: a hash in a URL is user input. `encode`, `encode_one` and `encode_hex` fail with a `500`,
//! because a number that can't be encoded is a bug and not user input.
//!
//! A handler can also take the services with `Inject`: `Inject<Hashids>` is the default connection and
//! `Inject<HashidsManager>` the manager. With the manager, a connection is chosen by name:
//!
//! ```no_run
//! use laravel::container::Inject;
//! use laravel::routing::Params;
//! use laravel_rust_hashids::{Hashids, HashidsManager};
//!
//! async fn invoice(
//!     Params(hash): Params<String>,
//!     hashids: Inject<Hashids>,
//!     manager: Inject<HashidsManager>,
//! ) -> laravel::Result<String> {
//!     let number = hashids.decode_one::<i64>(&hash).map_err(|_| laravel::abort(404))?;
//!     Ok(manager.connection("invoices")?.encode_one(number)?)
//! }
//! ```
//!
//! # Configuration
//!
//! | Environment variable | Default | Effect |
//! | --- | --- | --- |
//! | `HASHIDS_CONNECTION` | `main` | The default connection's name. It must name a configured connection. |
//! | `HASHIDS_SALT` | none | The salt of `main`. A salt with a line feed stops the application. |
//! | `HASHIDS_LENGTH` | `0` | The minimum hash length of `main`, `0` to `1024`. |
//! | `HASHIDS_ALPHABET` | the default alphabet | The alphabet of `main`: 16 to 256 unique characters, without whitespace or control characters. |
//!
//! The environment strips one matching pair of quotes around a value, and reads `null`, `(null)`,
//! `empty` and `(empty)`, in any letter case, as not set. A salt that starts and ends with the same
//! quote, or that is one of those words, belongs in the configuration.
//!
//! # Differences from PHP
//!
//! The README lists every deliberate difference with its reason. In the bridge: connections are built
//! at boot instead of on first use, there is no `reconnect`, `disconnect`, `extend`, `driver` or
//! `setDefaultConnection` at runtime, the default `main` connection ships without PHP's `alternative`
//! example, and there is no config file to publish or merge: the [`HashidsConfig`] section is the
//! configuration.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod config;
mod manager;
mod provider;

#[cfg(test)]
mod tests;

use laravel::container::Inject;

pub use crate::config::HashidsConfig;
pub use crate::manager::{HashidsManager, ManagerError};
pub use crate::provider::HashidsServiceProvider;
pub use laravel_rust_hashids_core as core;
pub use laravel_rust_hashids_core::{
    ConfigError, DEFAULT_ALPHABET, Error, Hashids, MAX_ALPHABET_LENGTH, MAX_HASH_BYTES, MAX_MIN_LENGTH,
    MIN_ALPHABET_LENGTH, Number, Options,
};

/// Encodes numbers with the default connection. PHP: `Hashids::encode(...$numbers)`.
///
/// # Errors
///
/// A `500` when the numbers can't be encoded: none, a negative one, or a hash above 4096 bytes. Also
/// a `500` when `HashidsServiceProvider` isn't registered.
pub async fn encode<N: Number>(numbers: &[N]) -> laravel::Result<String> {
    let hashids: Inject<Hashids> = laravel::resolve().await?;
    Ok(hashids.encode(numbers)?)
}

/// Encodes one number with the default connection. PHP: `Hashids::encode($number)`.
///
/// # Errors
///
/// A `500` when the number is negative, or when `HashidsServiceProvider` isn't registered.
pub async fn encode_one<N: Number>(number: N) -> laravel::Result<String> {
    let hashids: Inject<Hashids> = laravel::resolve().await?;
    Ok(hashids.encode_one(number)?)
}

/// Decodes a hash with the default connection. PHP: `Hashids::decode($hash)`.
///
/// The hash passes the default connection's checks, or the call fails. Hashids doesn't authenticate a
/// hash: one made with another salt can pass and decode to other numbers, so authorize the id you get.
///
/// # Errors
///
/// A `404` when the hash fails the default connection's checks: it's empty, edited, too long, or holds
/// a number above `u64::MAX`. A `500` when `HashidsServiceProvider` isn't registered.
pub async fn decode(hash: &str) -> laravel::Result<Vec<u64>> {
    let hashids: Inject<Hashids> = laravel::resolve().await?;
    hashids.decode(hash).map_err(|_| laravel::abort(404))
}

/// Decodes a hash of exactly one number with the default connection, as `N`. PHP: `Hashids::decode($hash)[0]`.
///
/// # Errors
///
/// A `404` when [`decode`] fails, when the hash holds several numbers, or when the number doesn't fit
/// `N`. A `500` when `HashidsServiceProvider` isn't registered.
pub async fn decode_one<N: Number>(hash: &str) -> laravel::Result<N> {
    let hashids: Inject<Hashids> = laravel::resolve().await?;
    hashids.decode_one(hash).map_err(|_| laravel::abort(404))
}

/// Encodes a hexadecimal string with the default connection. PHP: `Hashids::encodeHex($hex)`.
///
/// # Errors
///
/// A `500` when the string is empty, isn't hexadecimal, or would make a hash above 4096 bytes. Also a
/// `500` when `HashidsServiceProvider` isn't registered.
pub async fn encode_hex(hex: &str) -> laravel::Result<String> {
    let hashids: Inject<Hashids> = laravel::resolve().await?;
    Ok(hashids.encode_hex(hex)?)
}

/// Decodes a hash of hexadecimal with the default connection. PHP: `Hashids::decodeHex($hash)`.
///
/// # Errors
///
/// A `404` for every hash that didn't come from [`encode_hex`]. A `500` when
/// `HashidsServiceProvider` isn't registered.
pub async fn decode_hex(hash: &str) -> laravel::Result<String> {
    let hashids: Inject<Hashids> = laravel::resolve().await?;
    hashids.decode_hex(hash).map_err(|_| laravel::abort(404))
}

/// A connection by name; the default connection when the name is empty. PHP: `Hashids::connection($name)`.
///
/// The connection is a copy of the manager's: it holds the same settings and gives the same hashes.
///
/// # Errors
///
/// A `500` when no connection has that name, or when `HashidsServiceProvider` isn't registered.
pub async fn connection(name: &str) -> laravel::Result<Hashids> {
    let manager: Inject<HashidsManager> = laravel::resolve().await?;
    Ok(manager.connection(name)?.clone())
}

/// The default connection. PHP: `Hashids::connection()`.
///
/// # Errors
///
/// A `500` when `HashidsServiceProvider` isn't registered. The provider's `boot` built every
/// connection, so a booted application has the default one.
pub async fn default_connection() -> laravel::Result<Hashids> {
    let manager: Inject<HashidsManager> = laravel::resolve().await?;
    Ok(manager.default_connection().clone())
}

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_hashids::version().is_empty());
/// ```
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
