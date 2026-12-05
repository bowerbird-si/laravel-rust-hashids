//! The settings of a [`Hashids`](crate::Hashids).

use std::fmt;

use crate::{ConfigError, DEFAULT_ALPHABET, Hashids};

/// Settings for a [`Hashids`](crate::Hashids).
///
/// PHP: the arguments of `new Hashids($salt, $minHashLength, $alphabet)`, and one entry of
/// `hashids.connections` with keys `salt`, `length` and `alphabet`.
///
/// [`Default`](Options::default) and [`new`](Options::new) are PHP's defaults: no salt, no minimum length
/// and the default alphabet. Omitted settings keep their default, as PHP's `HashidsFactory` fills them in.
///
/// ```
/// use laravel_rust_hashids_core::Options;
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let hashids = Options::new().salt("my salt").min_length(10).build()?;
/// assert_eq!(hashids.encode_one(1_u64)?, "7On5OLgYy9");
/// # Ok(())
/// # }
/// ```
///
/// The fields are public, so a caller that reads its settings one at a time can start from the
/// defaults and set each one:
///
/// ```
/// use laravel_rust_hashids_core::Options;
///
/// let mut options = Options::default();
/// options.salt = String::from("my salt");
/// options.min_length = 10;
/// assert_eq!(options, Options::new().salt("my salt").min_length(10));
/// ```
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    /// The salt (`HASHIDS_SALT` in Laravel for Rust). PHP: `salt`. Any text without a line feed.
    pub salt: String,
    /// The minimum hash length, `0..=1024` (`HASHIDS_LENGTH`). PHP: `length`, the constructor's
    /// `$minHashLength`.
    pub min_length: usize,
    /// The alphabet (`HASHIDS_ALPHABET`): at least 16 unique characters. PHP: `alphabet`.
    pub alphabet: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            salt: String::new(),
            min_length: 0,
            alphabet: DEFAULT_ALPHABET.to_owned(),
        }
    }
}

impl Options {
    /// PHP's defaults.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the salt.
    #[must_use]
    pub fn salt(mut self, salt: impl Into<String>) -> Self {
        self.salt = salt.into();
        self
    }

    /// Sets the minimum hash length, at most [`MAX_MIN_LENGTH`](crate::MAX_MIN_LENGTH).
    #[must_use]
    pub fn min_length(mut self, min_length: usize) -> Self {
        self.min_length = min_length;
        self
    }

    /// Sets the alphabet.
    #[must_use]
    pub fn alphabet(mut self, alphabet: impl Into<String>) -> Self {
        self.alphabet = alphabet.into();
        self
    }

    /// Builds the [`Hashids`].
    ///
    /// PHP: `HashidsFactory::make($config)`.
    ///
    /// # Errors
    ///
    /// A [`ConfigError`] when a setting isn't valid.
    pub fn build(&self) -> Result<Hashids, ConfigError> {
        Hashids::build(&self.salt, self.min_length, &self.alphabet)
    }
}

impl fmt::Debug for Options {
    /// Prints the salt as `<redacted>`: a salt is a secret.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Options")
            .field("salt", &"<redacted>")
            .field("min_length", &self.min_length)
            .field("alphabet", &self.alphabet)
            .finish_non_exhaustive()
    }
}
