//! The errors: building a `Hashids`, then encoding and decoding.

use std::fmt;

/// Building a [`Hashids`](crate::Hashids) failed.
///
/// PHP throws `InvalidArgumentException` for the first two. The others replace behaviour that crashes or
/// pads without end.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConfigError {
    /// The alphabet has fewer than 16 unique characters. PHP: `The Hashids alphabet must contain at least
    /// 16 unique characters.`
    #[non_exhaustive]
    AlphabetTooShort {
        /// How many unique characters the alphabet has.
        unique: usize,
    },
    /// The alphabet contains a space. PHP: `The Hashids alphabet can't contain spaces.`
    AlphabetSpace,
    /// The alphabet has more than 256 unique characters. PHP has no limit.
    #[non_exhaustive]
    AlphabetTooLong {
        /// The number of unique characters seen before rejecting the alphabet.
        unique: usize,
    },
    /// The alphabet contains whitespace or a control character other than a space. PHP accepts it, and
    /// its `decode()` can't return a hash that ends with one of the characters its `trim()` strips.
    #[non_exhaustive]
    AlphabetCharacter {
        /// The first such character.
        character: char,
    },
    /// The salt contains a line feed. PHP crashes on most of them and splits the rest wrongly.
    SaltLineFeed,
    /// The minimum hash length is above 1024. PHP has no limit.
    #[non_exhaustive]
    MinLengthTooLarge {
        /// The minimum length that was asked for.
        min_length: usize,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::AlphabetTooShort { unique } => {
                write!(
                    f,
                    "the alphabet has {unique} unique characters; at least {} are needed",
                    crate::MIN_ALPHABET_LENGTH
                )
            }
            Self::AlphabetSpace => f.write_str("the alphabet contains a space"),
            Self::AlphabetTooLong { unique } => {
                write!(
                    f,
                    "the alphabet has {unique} unique characters; at most {} are allowed",
                    crate::MAX_ALPHABET_LENGTH
                )
            }
            Self::AlphabetCharacter { character } => {
                write!(
                    f,
                    "the alphabet contains whitespace or a control character: {character:?}"
                )
            }
            Self::SaltLineFeed => f.write_str("the salt contains a line feed"),
            Self::MinLengthTooLarge { min_length } => {
                write!(
                    f,
                    "the minimum hash length is {min_length}; at most {} is allowed",
                    crate::MAX_MIN_LENGTH
                )
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// Encoding or decoding failed.
///
/// PHP returns an empty string or an empty array for most of these. Each variant names the cause, and none
/// of them carries the input or the salt.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// There was nothing to encode or decode: `encode(&[])`, `encode_hex("")`, `decode("")` or
    /// `decode_hex("")`. PHP returns `''` or `[]`.
    Empty,
    /// A number to encode is negative. PHP returns `''`.
    Negative,
    /// `encode_hex` input has a character outside `0-9a-fA-F`. PHP returns `''`.
    NotHex,
    /// The hash is longer than 4096 bytes. PHP has no limit.
    TooLong,
    /// The hash isn't one this value produces: its numbers don't encode back to it, whitespace is
    /// around it, or a number is above `u128::MAX`. A hash made with another salt can pass the checks
    /// and decode to other numbers. PHP returns `[]`.
    InvalidHash,
    /// The hash is valid but holds a number above the requested type's range: above `u64::MAX` for
    /// [`decode`](crate::Hashids::decode), or above `i64::MAX` for `decode_one::<i64>`. PHP returns a
    /// decimal string.
    OutOfRange,
    /// [`decode_one`](crate::Hashids::decode_one) got a hash of several numbers. A hash that decodes
    /// always holds at least one, and an empty hash is [`Empty`](Self::Empty), so there are two or more.
    #[non_exhaustive]
    CountMismatch {
        /// How many numbers were expected: one.
        expected: usize,
        /// How many numbers the hash holds: two or more.
        found: usize,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Empty => f.write_str("nothing to encode or decode"),
            Self::Negative => f.write_str("a number to encode is negative"),
            Self::NotHex => f.write_str("the input isn't a hexadecimal string"),
            Self::TooLong => write!(f, "the hash is longer than {} bytes", crate::MAX_HASH_BYTES),
            Self::InvalidHash => f.write_str("the hash isn't one this configuration produces"),
            Self::OutOfRange => f.write_str("a number in the hash is too large for the requested type"),
            Self::CountMismatch { expected, found } => {
                write!(f, "the hash holds {found} numbers; expected {expected}")
            }
        }
    }
}

impl std::error::Error for Error {}
