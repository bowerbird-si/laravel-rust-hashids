//! The Hashids algorithm in Rust: encode non-negative integers into short strings and decode them
//! back, matching PHP's [hashids/hashids] 5.0.2 byte for byte. It is the core of `laravel-rust-hashids`,
//! the port of [`vinkla/hashids`] for Laravel for Rust, and has no dependencies.
//!
//! [hashids/hashids]: https://github.com/vinkla/hashids
//! [`vinkla/hashids`]: https://github.com/vinkla/laravel-hashids
//!
//! **Hashids is obfuscation, not encryption.** The salt isn't a key: a handful of hashes is enough to
//! recover the alphabet, and a hash made with another salt can decode to other numbers instead of
//! failing. Use it to hide sequence numbers in URLs, and authorize a decoded id as any other input.
//!
//! # Quick start
//!
//! ```
//! use laravel_rust_hashids_core::Hashids;
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let hashids = Hashids::new("my salt")?;
//! let hash = hashids.encode_one(42_u64)?;
//! assert_eq!(hash, "0m");
//! assert_eq!(hashids.decode_one::<u64>(&hash)?, 42);
//! assert_eq!(hashids.encode_hex("deadbeef")?, "6ebd09AX");
//! assert_eq!(hashids.decode_hex("6ebd09AX")?, "deadbeef");
//! # Ok(())
//! # }
//! ```
//!
//! For a minimum hash length or another alphabet, start from [`Options`]:
//!
//! ```
//! use laravel_rust_hashids_core::Options;
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let hashids = Options::new().salt("my salt").min_length(10).build()?;
//! assert_eq!(hashids.encode_one(1_u64)?, "7On5OLgYy9");
//! # Ok(())
//! # }
//! ```
//!
//! # Differences from PHP
//!
//! - Numbers are `u64` ([`Number`] also takes the smaller and the signed integer types). PHP accepts
//!   digit strings of any length and returns values above `PHP_INT_MAX` as strings.
//! - Invalid input is an error. PHP returns `''` or `[]`.
//! - `decode` doesn't trim whitespace, and `decode_hex` checks the marker digit that `encode_hex`
//!   writes.
//! - Limits PHP doesn't have: at most 256 unique alphabet characters, a minimum length of at most 1024,
//!   and hashes of at most 4096 bytes.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod error;
mod hashids;
mod number;
mod options;
#[cfg(test)]
mod tests;

pub use crate::error::{ConfigError, Error};
pub use crate::hashids::Hashids;
pub use crate::number::Number;
pub use crate::options::Options;

/// PHP's default alphabet: `a` to `z`, `A` to `Z`, `0` to `9`.
pub const DEFAULT_ALPHABET: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890";

/// The fewest unique characters an alphabet needs. PHP's own limit.
pub const MIN_ALPHABET_LENGTH: usize = 16;

/// The most unique characters an alphabet can have. PHP has no limit; decode shuffles the alphabet once
/// per number, so this bounds the work an untrusted hash can cause.
pub const MAX_ALPHABET_LENGTH: usize = 256;

/// The largest minimum hash length. PHP has no limit.
pub const MAX_MIN_LENGTH: usize = 1024;

/// The longest hash, in bytes, that encode returns or decode reads. PHP has no limit.
pub const MAX_HASH_BYTES: usize = 4096;
