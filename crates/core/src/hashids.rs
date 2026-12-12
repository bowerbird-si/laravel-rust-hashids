//! `Hashids`: the algorithm of PHP's `Hashids\Hashids`, with PHP's steps in PHP's order.
//!
//! Alphabets are vectors of `char`, because PHP's library counts Unicode scalar values since 4.0. A
//! shuffled alphabet is kept as a permutation of the construction-time alphabet, with the inverse
//! permutation next to it, so a shuffle is one pass of swaps and a character's position is a lookup.

use std::collections::HashSet;

use crate::error::{ConfigError, Error};
use crate::number::sealed::Sealed;
use crate::{
    DEFAULT_ALPHABET, MAX_ALPHABET_LENGTH, MAX_HASH_BYTES, MAX_MIN_LENGTH, MIN_ALPHABET_LENGTH, Number,
};

/// PHP's separators, `cfhistuCFHISTU`, in this order.
const SEPARATORS: [char; 14] = [
    'c', 'f', 'h', 'i', 's', 't', 'u', 'C', 'F', 'H', 'I', 'S', 'T', 'U',
];
/// PHP's `GUARD_DIV`.
const GUARD_DIV: usize = 12;
/// The mark of an ASCII code point that isn't in the alphabet.
const ABSENT: u16 = u16::MAX;
const HEX_DIGITS: [u8; 16] = *b"0123456789abcdef";

/// Encodes non-negative integers into short strings and decodes them back.
///
/// PHP: `Hashids\Hashids`. With the same salt, minimum length and alphabet, the hashes are PHP's, byte
/// for byte.
///
/// Hashids is obfuscation, not encryption. A handful of hashes is enough to recover the alphabet, and a
/// hash made with another salt can decode to other numbers instead of failing. A decoded id still needs
/// authorization.
///
/// A value is immutable and can be shared between threads. Its `Debug` output hides the salt and the
/// tables derived from it.
///
/// ```
/// use laravel_rust_hashids_core::{Error, Hashids};
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let hashids = Hashids::new("my salt")?;
/// assert_eq!(hashids.encode(&[1, 2, 3])?, "1dSoHw");
/// assert_eq!(hashids.decode("1dSoHw")?, [1, 2, 3]);
/// // This hash was made with another salt, and fails the checks. One that passes them
/// // decodes, to other numbers.
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Hashids {
    /// The salt's code points.
    salt: Vec<u32>,
    min_length: usize,
    /// The alphabet's characters in the order the construction left them.
    chars: Vec<char>,
    seps: Vec<char>,
    guards: Vec<char>,
    /// For each ASCII code point, its index in `chars`, or [`ABSENT`].
    ascii: [u16; 128],
    /// The characters of `chars` above ASCII, with their index, sorted by character.
    wide: Vec<(char, u16)>,
}

impl Default for Hashids {
    /// PHP's defaults: no salt, no minimum length, the default alphabet.
    fn default() -> Self {
        Self::assemble(&[], 0, DEFAULT_ALPHABET.chars().collect())
    }
}

impl Hashids {
    /// Builds a `Hashids` with PHP's default minimum length and alphabet.
    ///
    /// PHP: `new Hashids($salt)`. The salt is text: PHP guesses an encoding for bytes that aren't
    /// UTF-8 and replaces each bad byte with a question mark, which changes every hash. Those bytes
    /// don't compile here:
    ///
    /// ```compile_fail
    /// let hashids = laravel_rust_hashids_core::Hashids::new(b"caf\xe9");
    /// ```
    ///
    /// # Errors
    ///
    /// A [`ConfigError::SaltLineFeed`] when the salt contains a line feed.
    pub fn new(salt: &str) -> Result<Self, ConfigError> {
        Self::build(salt, 0, DEFAULT_ALPHABET)
    }

    /// Encodes numbers into one hash. PHP: `encode(...$numbers)`.
    ///
    /// Every number contributes its digits, and a separator follows all but the last. A number above
    /// `i64::MAX` that isn't last is read as `i64::MAX` when its separator is chosen, as PHP's native `%`
    /// does: that keeps these hashes interoperable with PHP.
    ///
    /// # Errors
    ///
    /// [`Error::Empty`] for no numbers; [`Error::TooLong`] for more than 2048 numbers, before any is
    /// read; [`Error::Negative`] for a negative number; [`Error::TooLong`] again when the hash would be
    /// longer than 4096 bytes.
    ///
    /// Only integers encode. PHP also takes digit strings, floats and booleans; here they don't compile:
    ///
    /// ```compile_fail
    /// let hashids = laravel_rust_hashids_core::Hashids::default();
    /// let _ = hashids.encode(&["123"]);
    /// ```
    ///
    /// ```compile_fail
    /// let hashids = laravel_rust_hashids_core::Hashids::default();
    /// let _ = hashids.encode(&[1.5]);
    /// ```
    pub fn encode<N: Number>(&self, numbers: &[N]) -> Result<String, Error> {
        self.encode_all(numbers)
    }

    /// Encodes one number: the common case of an id in a URL. PHP: `encode($number)`.
    ///
    /// # Errors
    ///
    /// [`Error::Negative`] for a negative number. A single number always fits.
    pub fn encode_one<N: Number>(&self, number: N) -> Result<String, Error> {
        self.encode_all(std::slice::from_ref(&number))
    }

    /// Decodes a hash into its numbers. PHP: `decode($hash)`.
    ///
    /// The hash has to be one this value produces: its numbers are encoded again, and the result has to
    /// be the same hash. One that isn't, or that has whitespace around it, is [`Error::InvalidHash`]. PHP
    /// trims whitespace first and returns `[]`. Any hash this value produces passes: one made with
    /// another salt can pass too, and decode to other numbers. Hashids doesn't authenticate a hash, so a
    /// decoded id still needs authorization.
    ///
    /// # Errors
    ///
    /// [`Error::Empty`] for an empty hash, [`Error::TooLong`] above 4096 bytes,
    /// [`Error::InvalidHash`] for a hash that fails the checks, and [`Error::OutOfRange`] for a hash
    /// that passes them with a number above `u64::MAX`, up to `u128::MAX`. Above that it's
    /// [`Error::InvalidHash`].
    pub fn decode(&self, hash: &str) -> Result<Vec<u64>, Error> {
        self.decode_all(hash)?
            .into_iter()
            .map(|number| u64::try_from(number).map_err(|_| Error::OutOfRange))
            .collect()
    }

    /// Decodes a hash of exactly one number, as `N`. PHP: `decode($hash)[0]`.
    ///
    /// # Errors
    ///
    /// First what [`decode`](Self::decode) returns for a hash that fails the checks ([`Error::Empty`],
    /// [`Error::TooLong`], [`Error::InvalidHash`]). Then [`Error::CountMismatch`] when the hash holds
    /// several numbers, before any number is narrowed. Then [`Error::OutOfRange`] for a number above
    /// `u64::MAX`, and above `N`'s range.
    pub fn decode_one<N: Number>(&self, hash: &str) -> Result<N, Error> {
        let numbers = self.decode_all(hash)?;
        let [number] = numbers[..] else {
            return Err(Error::CountMismatch {
                expected: 1,
                found: numbers.len(),
            });
        };
        let number = u64::try_from(number).map_err(|_| Error::OutOfRange)?;
        N::from_u64(number).ok_or(Error::OutOfRange)
    }

    /// Encodes a hexadecimal string into one hash. PHP: `encodeHex($str)`.
    ///
    /// The string is read in chunks of 12 hex digits, and each chunk becomes a number with a marker
    /// digit in front. Upper and lower case give the same hash.
    ///
    /// # Errors
    ///
    /// [`Error::Empty`] for an empty string; [`Error::TooLong`] for more than 2048 chunks, before the
    /// digits are read; [`Error::NotHex`] for a character outside `0-9a-fA-F`; [`Error::TooLong`] again
    /// when the hash would be longer than 4096 bytes.
    pub fn encode_hex(&self, hex: &str) -> Result<String, Error> {
        if hex.is_empty() {
            return Err(Error::Empty);
        }
        let bytes = hex.as_bytes();
        // One chunk makes one number, so more than half the cap in chunks can't fit. Say so before the
        // digits are read or the chunks are collected.
        if bytes.len().div_ceil(12) > MAX_HASH_BYTES / 2 {
            return Err(Error::TooLong);
        }
        if !bytes.iter().all(u8::is_ascii_hexdigit) {
            return Err(Error::NotHex);
        }
        let mut numbers = Vec::with_capacity(bytes.len().div_ceil(12));
        for chunk in bytes.chunks(12) {
            // A marker digit, then the chunk: at most 13 hex digits, so it always fits.
            numbers.push(chunk.iter().fold(1_u64, |value, &byte| {
                let digit = match byte {
                    b'0'..=b'9' => byte - b'0',
                    b'a'..=b'f' => byte - b'a' + 10,
                    _ => byte - b'A' + 10,
                };
                value * 16 + u64::from(digit)
            }));
        }
        self.encode_all(&numbers)
    }

    /// Decodes a hash of [`encode_hex`](Self::encode_hex) back into hex, in lower case. PHP:
    /// `decodeHex($hash)`.
    ///
    /// Every number must carry the marker and chunk lengths `encode_hex` writes. PHP drops the first
    /// hex digit of every number without looking, so `decodeHex(encode(47))` gives it `f`; here that
    /// hash is [`Error::InvalidHash`].
    ///
    /// # Errors
    ///
    /// What [`decode`](Self::decode) returns, and [`Error::InvalidHash`] for a hash that didn't come
    /// from `encode_hex`.
    pub fn decode_hex(&self, hash: &str) -> Result<String, Error> {
        let numbers = self.decode(hash)?;
        let mut out = String::with_capacity(12 * numbers.len());
        for (index, &number) in numbers.iter().enumerate() {
            if index + 1 == numbers.len() {
                if number == 0 {
                    return Err(Error::InvalidHash);
                }
                // The last chunk: a marker digit, then 1 to 12 digits.
                let digits = number.ilog(16) as usize + 1;
                if !(2..=13).contains(&digits) || number >> (4 * (digits - 1)) != 1 {
                    return Err(Error::InvalidHash);
                }
                push_hex(&mut out, number, digits - 1);
            } else if number >> 48 != 1 {
                // Every other chunk: a marker digit, then exactly 12 digits.
                return Err(Error::InvalidHash);
            } else {
                push_hex(&mut out, number, 12);
            }
        }
        Ok(out)
    }

    /// The minimum hash length. PHP: the constructor's `$minHashLength`.
    #[must_use]
    pub fn min_length(&self) -> usize {
        self.min_length
    }

    /// PHP's constructor: validate, then assemble.
    pub(crate) fn build(salt: &str, min_length: usize, alphabet: &str) -> Result<Self, ConfigError> {
        if salt.contains('\n') {
            return Err(ConfigError::SaltLineFeed);
        }
        // PHP removes duplicates, keeping the first occurrence. It counts Unicode scalar values.
        let mut unique: Vec<char> = Vec::with_capacity(alphabet.len().min(MAX_ALPHABET_LENGTH));
        let mut seen = HashSet::new();
        for character in alphabet.chars() {
            if seen.insert(character) {
                if unique.len() == MAX_ALPHABET_LENGTH {
                    return Err(ConfigError::AlphabetTooLong {
                        unique: MAX_ALPHABET_LENGTH + 1,
                    });
                }
                unique.push(character);
            }
        }
        if unique.len() < MIN_ALPHABET_LENGTH {
            return Err(ConfigError::AlphabetTooShort { unique: unique.len() });
        }
        if unique.contains(&' ') {
            return Err(ConfigError::AlphabetSpace);
        }
        if let Some(character) = unique
            .iter()
            .copied()
            .find(|c| c.is_whitespace() || c.is_control())
        {
            return Err(ConfigError::AlphabetCharacter { character });
        }
        if min_length > MAX_MIN_LENGTH {
            return Err(ConfigError::MinLengthTooLarge { min_length });
        }
        // A shuffle turns over the salt's code points at most `MAX_ALPHABET_LENGTH` times, so nothing
        // reads past that many: the rest of a long salt isn't kept.
        let salt: Vec<u32> = salt.chars().take(MAX_ALPHABET_LENGTH).map(u32::from).collect();
        Ok(Self::assemble(&salt, min_length, unique))
    }

    /// The constructor's steps on settings that are known to be valid.
    fn assemble(salt: &[u32], min_length: usize, unique: Vec<char>) -> Self {
        // The separators that are in the alphabet, in the separators' order; then the alphabet without
        // its separators, in the alphabet's order.
        let in_alphabet = |character: char| unique.contains(&character);
        let mut seps: Vec<char> = SEPARATORS.iter().copied().filter(|&c| in_alphabet(c)).collect();
        let mut alphabet: Vec<char> = unique
            .iter()
            .copied()
            .filter(|&c| !SEPARATORS.contains(&c))
            .collect();
        shuffle(&mut seps, salt);
        // PHP: no separators left, or more than SEP_DIV (3.5) alphabet characters per separator. Then
        // separators are taken from the alphabet's start until there are ceil(alphabet / 3.5) of them.
        if seps.is_empty() || alphabet.len() * 2 > seps.len() * 7 {
            let seps_length = (alphabet.len() * 2).div_ceil(7);
            if seps_length > seps.len() {
                let diff = seps_length - seps.len();
                seps.extend_from_slice(&alphabet[..diff]);
                alphabet.drain(..diff);
            }
        }
        shuffle(&mut alphabet, salt);
        // PHP takes its guards from the alphabet: ceil(alphabet / 12) characters. When fewer than 3
        // characters are left, which an alphabet of 16 characters that holds all 14 separators reaches,
        // they come from the separators' start instead.
        let guard_count = alphabet.len().div_ceil(GUARD_DIV);
        let guards: Vec<char> = if alphabet.len() < 3 {
            seps.drain(..guard_count).collect()
        } else {
            alphabet.drain(..guard_count).collect()
        };

        // Position tables for the alphabet as it is now.
        let mut ascii = [ABSENT; 128];
        let mut wide = Vec::new();
        for (index, &character) in alphabet.iter().enumerate() {
            if (character as u32) < 128 {
                ascii[character as usize] = index as u16;
            } else {
                wide.push((character, index as u16));
            }
        }
        wide.sort_unstable();

        Self {
            salt: salt.to_vec(),
            min_length,
            chars: alphabet,
            seps,
            guards,
            ascii,
            wide,
        }
    }

    /// The index of a character of the alphabet, or `None` when it isn't one.
    fn index_of(&self, character: char) -> Option<u16> {
        if (character as u32) < 128 {
            let index = self.ascii[character as usize];
            (index != ABSENT).then_some(index)
        } else {
            let position = self.wide.binary_search_by_key(&character, |&(c, _)| c).ok()?;
            Some(self.wide[position].1)
        }
    }

    /// The code points PHP shuffles with before each number: `lottery . salt . alphabet`, cut to the
    /// alphabet's length. Returns the salt's length.
    fn shuffle_salt(&self, lottery: char, state: &Order, prefix: &mut [u32]) -> usize {
        let len = state.len();
        prefix[0] = u32::from(lottery);
        let salt = self.salt.len().min(len - 1);
        prefix[1..=salt].copy_from_slice(&self.salt[..salt]);
        let mut length = salt + 1;
        for &index in &state.order[..len - length] {
            prefix[length] = u32::from(self.chars[usize::from(index)]);
            length += 1;
        }
        length
    }

    /// PHP's `encode()`, for numbers of any size. `decode` uses it for its canonical check.
    fn encode_all<T: Sealed>(&self, numbers: &[T]) -> Result<String, Error> {
        if numbers.is_empty() {
            return Err(Error::Empty);
        }
        // Every number adds at least one character and, except the last, a separator. Past half the
        // cap in numbers no hash fits: say so before touching any.
        if numbers.len() > MAX_HASH_BYTES / 2 {
            return Err(Error::TooLong);
        }
        let mut numbers_hash = 0_u128;
        for (position, number) in numbers.iter().enumerate() {
            numbers_hash += number.to_u128().ok_or(Error::Negative)? % (position as u128 + 100);
        }
        let len = self.chars.len();
        let mut state = Order::new(len);
        let lottery = self.chars[(numbers_hash % len as u128) as usize];
        let mut out = String::with_capacity(numbers.len() + 2);
        out.push(lottery);
        let mut prefix = [0_u32; MAX_ALPHABET_LENGTH];
        for (position, number) in numbers.iter().enumerate() {
            let number = number.to_u128().ok_or(Error::Negative)?;
            let salt_length = self.shuffle_salt(lottery, &state, &mut prefix);
            state.shuffle(&prefix[..salt_length]);
            let start = out.len();
            self.push_hash(&mut out, number, &state);
            if position + 1 < numbers.len() {
                let first = out[start..].chars().next().map_or(0, u128::from);
                // PHP's native `%` reads a digit string above PHP_INT_MAX as PHP_INT_MAX.
                let saturated = number.min(i64::MAX as u128);
                let index = (saturated % (first + position as u128)) % self.seps.len() as u128;
                out.push(self.seps[index as usize]);
            }
            if out.len() > MAX_HASH_BYTES {
                return Err(Error::TooLong);
            }
        }
        if out.chars().count() < self.min_length {
            return self.pad(out, numbers_hash, &mut state);
        }
        Ok(out)
    }

    /// PHP's `hash()`: the number in the alphabet's digits, most significant first.
    fn push_hash(&self, out: &mut String, number: u128, state: &Order) {
        // The smallest alphabet has 2 characters, so a 128-bit number has at most 128 digits.
        let mut digits = [0_u16; 128];
        let mut count = 0;
        digits_of(number, state.len(), |digit| {
            digits[count] = state.order[digit];
            count += 1;
        });
        out.extend(
            digits[..count]
                .iter()
                .rev()
                .map(|&index| self.chars[usize::from(index)]),
        );
    }

    /// PHP's guards and padding loop: guards on both ends, then whole alphabets around the hash until it
    /// is long enough, cutting the overshoot from the middle.
    fn pad(&self, body: String, numbers_hash: u128, state: &mut Order) -> Result<String, Error> {
        let len = self.chars.len();
        // Each round puts half an alphabet in front; a round that overshoots is cut back to the minimum.
        let slack = self.min_length + len + 1;
        let mut buffer: Vec<char> = Vec::with_capacity(2 * slack + body.len());
        buffer.resize(slack, '\0');
        buffer.extend(body.chars());
        let mut start = slack;
        let mut end = buffer.len();
        let first = u128::from(buffer[start]);
        let index = (numbers_hash + first) % self.guards.len() as u128;
        start -= 1;
        buffer[start] = self.guards[index as usize];
        if end - start < self.min_length {
            let third = u128::from(buffer[start + 2]);
            let index = (numbers_hash + third) % self.guards.len() as u128;
            buffer.push(self.guards[index as usize]);
            end += 1;
        }
        let half = len / 2;
        let mut prefix = [0_u32; MAX_ALPHABET_LENGTH];
        while end - start < self.min_length {
            // PHP: `shuffle($alphabet, $alphabet)`.
            for (slot, &index) in prefix[..len].iter_mut().zip(&state.order[..len]) {
                *slot = u32::from(self.chars[usize::from(index)]);
            }
            state.shuffle(&prefix[..len]);
            // PHP: the alphabet's second half in front, its first half at the end.
            let head = len - half;
            start -= head;
            for (slot, &index) in buffer[start..start + head]
                .iter_mut()
                .zip(&state.order[half..len])
            {
                *slot = self.chars[usize::from(index)];
            }
            buffer.extend(
                state.order[..half]
                    .iter()
                    .map(|&index| self.chars[usize::from(index)]),
            );
            end = buffer.len();
            if end - start > self.min_length {
                start += (end - start - self.min_length) / 2;
                end = start + self.min_length;
            }
        }
        let mut out = String::with_capacity(buffer[start..end].iter().map(|c| c.len_utf8()).sum());
        out.extend(buffer[start..end].iter().copied());
        if out.len() > MAX_HASH_BYTES {
            return Err(Error::TooLong);
        }
        Ok(out)
    }

    /// PHP's `decode()`, with numbers up to `u128::MAX`.
    fn decode_all(&self, hash: &str) -> Result<Vec<u128>, Error> {
        if hash.is_empty() {
            return Err(Error::Empty);
        }
        if hash.len() > MAX_HASH_BYTES {
            return Err(Error::TooLong);
        }
        // PHP replaces the guards with spaces and keeps the middle of two or three parts. A hash it
        // produces holds one or two guards: padding comes around them, and the lottery and the digits
        // sit between them. So the body ends at the second guard. A hash with more guards fails too:
        // at the end its numbers are encoded again and compared with the whole hash.
        let mut body = hash;
        let mut start = 0;
        let mut guards = 0;
        for (index, character) in hash.char_indices() {
            if !self.guards.contains(&character) {
                continue;
            }
            guards += 1;
            if guards == 1 {
                start = index + character.len_utf8();
                continue;
            }
            body = &hash[start..index];
            break;
        }
        if guards == 1 {
            body = &hash[start..];
        }
        let mut chars = body.chars();
        let lottery = chars.next().ok_or(Error::InvalidHash)?;
        if self.index_of(lottery).is_none() {
            return Err(Error::InvalidHash);
        }
        let rest = chars.as_str();
        let known = |c: char| self.index_of(c).is_some() || self.seps.contains(&c);
        if !rest.chars().all(known) {
            return Err(Error::InvalidHash);
        }

        let mut state = Order::new(self.chars.len());
        let mut prefix = [0_u32; MAX_ALPHABET_LENGTH];
        let mut numbers = Vec::new();
        let mut number = 0_u128;
        let mut digits = 0;
        for character in rest.chars() {
            if self.seps.contains(&character) {
                if digits == 0 {
                    return Err(Error::InvalidHash);
                }
                numbers.push(number);
                number = 0;
                digits = 0;
                continue;
            }
            if digits == 0 {
                let salt_length = self.shuffle_salt(lottery, &state, &mut prefix);
                state.shuffle(&prefix[..salt_length]);
            }
            let Some(index) = self.index_of(character) else {
                return Err(Error::InvalidHash);
            };
            number = extend(number, self.chars.len(), state.position[usize::from(index)])
                .ok_or(Error::InvalidHash)?;
            digits += 1;
        }
        if digits == 0 {
            return Err(Error::InvalidHash);
        }
        numbers.push(number);

        // PHP encodes the numbers again and keeps them only when that gives the same hash.
        match self.encode_all(&numbers) {
            Ok(canonical) if canonical == hash => Ok(numbers),
            _ => Err(Error::InvalidHash),
        }
    }
}

impl std::fmt::Debug for Hashids {
    /// Prints the minimum length and the alphabet's length, and hides the salt and the tables derived
    /// from it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hashids")
            .field("min_length", &self.min_length)
            .field("alphabet_len", &self.chars.len())
            .finish_non_exhaustive()
    }
}

/// A shuffled alphabet: a permutation of the construction-time alphabet and its inverse.
struct Order {
    order: [u16; MAX_ALPHABET_LENGTH],
    position: [u16; MAX_ALPHABET_LENGTH],
    len: usize,
}

impl Order {
    /// The identity permutation of `len` characters.
    fn new(len: usize) -> Self {
        let mut order = [0_u16; MAX_ALPHABET_LENGTH];
        let mut position = [0_u16; MAX_ALPHABET_LENGTH];
        for (index, (slot, inverse)) in order.iter_mut().zip(&mut position).enumerate().take(len) {
            *slot = index as u16;
            *inverse = index as u16;
        }
        Self { order, position, len }
    }

    fn len(&self) -> usize {
        self.len
    }

    /// PHP's `shuffle()`, in place, for an alphabet of the same characters.
    fn shuffle(&mut self, salt: &[u32]) {
        for (i, j) in Swaps::new(self.len, salt) {
            self.order.swap(i, j);
            self.position
                .swap(usize::from(self.order[i]), usize::from(self.order[j]));
        }
    }
}

/// The swaps of PHP's `shuffle()` for an alphabet of `len` characters and a salt, in order.
struct Swaps<'a> {
    salt: &'a [u32],
    i: usize,
    v: usize,
    p: u64,
}

impl<'a> Swaps<'a> {
    fn new(len: usize, salt: &'a [u32]) -> Self {
        Self {
            salt,
            i: len,
            v: 0,
            p: 0,
        }
    }
}

impl Iterator for Swaps<'_> {
    type Item = (usize, usize);

    fn next(&mut self) -> Option<Self::Item> {
        // PHP returns the alphabet as it is for an empty salt.
        if self.i <= 1 || self.salt.is_empty() {
            return None;
        }
        self.i -= 1;
        self.v %= self.salt.len();
        let int = u64::from(self.salt[self.v]);
        self.p += int;
        let j = ((int + self.v as u64 + self.p) % self.i as u64) as usize;
        self.v += 1;
        Some((self.i, j))
    }
}

/// PHP's `shuffle($alphabet, $salt)` on a slice of characters: the construction's shuffles.
pub(crate) fn shuffle(alphabet: &mut [char], salt: &[u32]) {
    for (i, j) in Swaps::new(alphabet.len(), salt) {
        alphabet.swap(i, j);
    }
}

/// PHP's `hash()`: the number's digit positions in an alphabet of `len` characters, least significant
/// first. A zero has one digit.
pub(crate) fn digits_of(mut number: u128, len: usize, mut digit: impl FnMut(usize)) {
    loop {
        digit((number % len as u128) as usize);
        number /= len as u128;
        if number == 0 {
            return;
        }
    }
}

/// One digit of PHP's `unhash()`: `number * len + position`, or `None` above `u128::MAX`.
pub(crate) fn extend(number: u128, len: usize, position: u16) -> Option<u128> {
    number.checked_mul(len as u128)?.checked_add(u128::from(position))
}

/// PHP's `unhash()` for digit positions in an alphabet of `len` characters, most significant first.
/// `None` when the number doesn't fit `u128`. PHP's library has no such limit.
#[cfg(test)]
pub(crate) fn unhash(len: usize, positions: impl IntoIterator<Item = u16>) -> Option<u128> {
    positions
        .into_iter()
        .try_fold(0_u128, |number, position| extend(number, len, position))
}

/// Writes the last `digits` hex digits of `value`, in lower case.
fn push_hex(out: &mut String, mut value: u64, digits: usize) {
    let mut buffer = [b'0'; 16];
    for slot in buffer[..digits].iter_mut().rev() {
        *slot = HEX_DIGITS[(value & 0xf) as usize];
        value >>= 4;
    }
    out.extend(buffer[..digits].iter().map(|&byte| char::from(byte)));
}

/// PHP's protected state and helpers, against the vectors the pinned PHP image produced. These need
/// this module's internals, so they live here and not in `tests/conformance.rs`.
#[cfg(test)]
mod internal_tests {
    use super::*;

    fn cases(group: &str) -> Vec<serde_json::Value> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../conformance/fixtures/cases")
            .join(format!("{group}.json"));
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let file: serde_json::Value = serde_json::from_str(&text).unwrap();
        file["cases"].as_array().expect("cases").clone()
    }

    fn case(group: &str, id: &str) -> serde_json::Value {
        cases(group)
            .into_iter()
            .find(|case| case["id"] == id)
            .unwrap_or_else(|| panic!("no case {id} in {group}"))
    }

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    fn text(characters: &[char]) -> String {
        characters.iter().collect()
    }

    /// A `construct` step's arguments, as this crate takes them: `None` when they aren't what a
    /// `&str` and a `usize` can hold.
    fn settings(args: &[serde_json::Value]) -> Option<(String, usize, String)> {
        let text = |index: usize, default: &str| match args.get(index) {
            None | Some(serde_json::Value::Null) => Some(default.to_owned()),
            Some(serde_json::Value::String(text)) => Some(text.clone()),
            _ => None,
        };
        let salt = text(0, "")?;
        let min_length = match args.get(1) {
            None | Some(serde_json::Value::Null) => 0,
            Some(value) => usize::try_from(value.as_u64()?).ok()?,
        };
        let alphabet = text(2, DEFAULT_ALPHABET)?;
        Some((salt, min_length, alphabet))
    }

    /// The alphabet, separators and guards PHP derives, for every instance of the `construct` group
    /// this crate builds.
    #[test]
    fn inspect_tables_match_php() {
        let mut checked = 0;
        let mut left = 0;
        for case in cases("construct") {
            let setup = &case["setup"];
            let (salt, min_length, alphabet) = settings(&[
                setup["salt"].clone(),
                setup["min_hash_length"].clone(),
                setup["alphabet"].clone(),
            ])
            .expect("the setup's settings are text");
            let mut handles: Vec<Option<Hashids>> = vec![
                None,
                Some(Hashids::build(&salt, min_length, &alphabet).expect("the setup builds")),
            ];
            for step in case["steps"].as_array().expect("steps") {
                let args = step["args"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                let php = &step["php"]["ok"];
                match step["call"].as_str().expect("a call") {
                    "construct" => handles.push(settings(args).and_then(|(salt, min_length, alphabet)| {
                        Hashids::build(&salt, min_length, &alphabet).ok()
                    })),
                    "inspect" => {
                        let handle = step["target"].as_str().unwrap_or("h1")[1..]
                            .parse::<usize>()
                            .expect("a number");
                        let Some(hashids) = handles[handle].as_ref() else {
                            // PHP built it and this crate rejects it on purpose (a diverged ability).
                            assert!(php.is_object(), "PHP built it too: {php}");
                            left += 1;
                            continue;
                        };
                        let context = format!("{}: {step}", case["id"]);
                        assert_eq!(
                            php["alphabet"].as_str().expect("PHP's alphabet"),
                            text(&hashids.chars),
                            "{context}"
                        );
                        assert_eq!(
                            php["seps"].as_str().expect("PHP's separators"),
                            text(&hashids.seps),
                            "{context}"
                        );
                        assert_eq!(
                            php["guards"].as_str().expect("PHP's guards"),
                            text(&hashids.guards),
                            "{context}"
                        );
                        assert_eq!(
                            php["min_hash_length"].as_u64().expect("PHP's minimum length"),
                            hashids.min_length as u64,
                            "{context}"
                        );
                        let salt: String = hashids
                            .salt
                            .iter()
                            .map(|&point| char::from_u32(point).expect("UTF-8"))
                            .collect();
                        assert_eq!(php["salt"].as_str().expect("PHP's salt"), salt, "{context}");
                        checked += 1;
                    }
                    _ => {}
                }
            }
        }
        eprintln!("inspect: {checked} instances match PHP's tables, {left} are rejected on purpose");
        assert_eq!(
            (checked, left),
            (29, 17),
            "every instance PHP inspects is compared or rejected on purpose"
        );
    }

    #[test]
    fn shuffle_vectors_match_php() {
        let mut checked = 0;
        for step in case("helpers", "shuffle-vectors")["steps"]
            .as_array()
            .expect("steps")
        {
            let args = step["args"].as_array().expect("arguments");
            let (alphabet, salt) = (
                args[0].as_str().expect("an alphabet"),
                args[1].as_str().expect("a salt"),
            );
            if let Some(expected) = step["php"]["ok"].as_str() {
                let mut shuffled = chars(alphabet);
                shuffle(
                    &mut shuffled,
                    &chars(salt).into_iter().map(u32::from).collect::<Vec<_>>(),
                );
                assert_eq!(text(&shuffled), expected, "shuffle({alphabet:?}, {salt:?})");
                checked += 1;
            } else {
                // PHP crashes on salts it splits wrongly; this crate refuses them earlier.
                assert!(salt.contains('\n'), "{salt:?}");
            }
        }
        assert_eq!(checked, 10);
    }

    #[test]
    fn hash_vectors_match_php() {
        for step in case("helpers", "hash-vectors")["steps"]
            .as_array()
            .expect("steps")
        {
            let args = step["args"].as_array().expect("arguments");
            let number = match &args[0] {
                serde_json::Value::Number(number) => u128::from(number.as_u64().expect("a number")),
                serde_json::Value::String(text) => text.parse().expect("a number"),
                _ => panic!("a number"),
            };
            let alphabet = chars(args[1].as_str().expect("an alphabet"));
            let mut digits = Vec::new();
            digits_of(number, alphabet.len(), |digit| digits.push(alphabet[digit]));
            digits.reverse();
            assert_eq!(
                text(&digits),
                step["php"]["ok"].as_str().expect("PHP's hash"),
                "hash({args:?})"
            );
        }
    }

    #[test]
    fn unhash_vectors_match_php() {
        for step in case("helpers", "unhash-vectors")["steps"]
            .as_array()
            .expect("steps")
        {
            let args = step["args"].as_array().expect("arguments");
            let (input, alphabet) = (
                args[0].as_str().expect("an input"),
                chars(args[1].as_str().expect("an alphabet")),
            );
            // Each character's position in the alphabet, or `None` for one that isn't in it.
            let positions: Vec<Option<u16>> = input
                .chars()
                .map(|c| {
                    alphabet
                        .iter()
                        .position(|&a| a == c)
                        .map(|position| position as u16)
                })
                .collect();
            let php = match &step["php"]["ok"] {
                serde_json::Value::Number(number) => u128::from(number.as_u64().expect("a number")),
                serde_json::Value::String(text) => text.parse().expect("PHP's number"),
                other => panic!("unhash({args:?}): PHP gave {other}"),
            };
            // PHP reads an unknown character's position as `false`, which counts as 0. Here `decode`
            // refuses such a hash before it reads a position (`tests/conformance.rs`, which runs
            // `decode/unknown-ascii` and `decode/unknown-multibyte`).
            let as_php = positions.iter().copied().map(Option::unwrap_or_default);
            assert_eq!(unhash(alphabet.len(), as_php), Some(php), "unhash({args:?})");
        }
    }

    /// A vector's length and capacity.
    fn shape<T>(vector: &Vec<T>) -> (usize, usize) {
        (vector.len(), vector.capacity())
    }

    #[test]
    fn no_shuffle_cache_grows_with_decodes() {
        // PHP remembers every shuffled alphabet an instance sees, and a decode adds one per number,
        // so memory grows with what is decoded. A `Hashids` has nothing to grow:
        // the destructuring fails to compile when a field is added, and then this test decides
        // with it whether that field may grow.
        let hashids = Hashids::default();
        let Hashids {
            salt,
            min_length: _,
            chars,
            seps,
            guards,
            ascii: _,
            wide,
        } = &hashids;
        let before = [shape(salt), shape(chars), shape(seps), shape(guards), shape(wide)];
        for number in 0..10_000_u64 {
            let _ = hashids.decode(&format!("z{number}"));
        }
        for byte in b'!'..=b'~' {
            let _ = hashids.decode(&(byte as char).to_string());
        }
        let _ = hashids.decode("o2fXhV");
        let after = [shape(salt), shape(chars), shape(seps), shape(guards), shape(wide)];
        assert_eq!(before, after);
        assert_eq!(hashids.decode("o2fXhV").unwrap(), [1, 2, 3]);
        assert_eq!(hashids.encode(&[1, 2, 3]).unwrap(), "o2fXhV");
    }

    #[test]
    fn a_long_salt_keeps_only_its_first_256_code_points() {
        // No shuffle reads further: it turns over the salt fewer than `MAX_ALPHABET_LENGTH` times.
        let prefix: String = (0..MAX_ALPHABET_LENGTH)
            .map(|index| ['x', 'é', '日', '😀'][index % 4])
            .collect();
        let long = Hashids::new(&format!("{prefix}{}", "y".repeat(8 * 1024 * 1024))).unwrap();
        let kept = Hashids::new(&prefix).unwrap();
        let Hashids { salt, .. } = &long;
        let first: Vec<u32> = prefix.chars().map(u32::from).collect();
        assert_eq!(salt.as_slice(), first.as_slice());
        let numbers = [u64::MAX, 1, 2];
        assert_eq!(long.encode(&numbers).unwrap(), kept.encode(&numbers).unwrap());
        // The rest of the salt is still checked.
        assert!(matches!(
            Hashids::new(&format!("{prefix}\n")),
            Err(ConfigError::SaltLineFeed)
        ));
        // The code points it keeps do matter: with the default alphabet a shuffle reads the first
        // few dozen, so a change at index 32 changes every hash.
        let other: String = prefix
            .chars()
            .enumerate()
            .map(|(index, character)| if index == 32 { 'z' } else { character })
            .collect();
        assert_ne!(
            Hashids::new(&other).unwrap().encode(&numbers).unwrap(),
            kept.encode(&numbers).unwrap()
        );
    }
}
