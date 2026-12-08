//! The library's conformance cases from `conformance/fixtures/cases`, run through this crate with PHP's
//! results as the oracle. A failure names its case: `group/case-id`, step and operation.
//!
//! PHP's results that this crate replaces on purpose are checked against the replacement, ability by
//! ability: `parity.toml` and the README's "Differences from PHP" list them, and
//! `diverged_matches_parity_toml` keeps [`DIVERGED`] equal to that file.
//!
//! The steps that read PHP's protected state and helpers (`inspect`, `shuffle`, `hash`, `unhash`,
//! `multi_byte_split`) need this crate's internals: `src/tests.rs` checks their vectors.
//!
//! Input this crate can't express (a digit string, a float, bytes that aren't UTF-8) is left to the
//! compiler: the `compile_fail` examples on `encode` and on `Hashids::new`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{collections::BTreeSet, fs, path::PathBuf};

use laravel_rust_hashids_core::{ConfigError, DEFAULT_ALPHABET, Error, Hashids, MAX_HASH_BYTES, Options};
use serde_json::Value;

/// The kind of a configuration error. The variants are `#[non_exhaustive]`, so this test compares
/// kinds instead of values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    TooShort,
    Space,
    TooLong,
    Character,
    LineFeed,
    Length,
}

impl Kind {
    fn of(error: &ConfigError) -> Self {
        match error {
            ConfigError::AlphabetTooShort { .. } => Self::TooShort,
            ConfigError::AlphabetSpace => Self::Space,
            ConfigError::AlphabetTooLong { .. } => Self::TooLong,
            ConfigError::AlphabetCharacter { .. } => Self::Character,
            ConfigError::SaltLineFeed => Self::LineFeed,
            ConfigError::MinLengthTooLarge { .. } => Self::Length,
            _ => unreachable!("a configuration error this test doesn't know"),
        }
    }
}

/// The library abilities `parity.toml` marks diverged, with the configuration error that replaces PHP's
/// behaviour where there is one.
const DIVERGED: &[(&str, Option<Kind>)] = &[
    ("hashids.construct.salt.line-feed", Some(Kind::LineFeed)),
    ("hashids.construct.min-hash-length.limits", Some(Kind::Length)),
    ("hashids.construct.alphabet-encoding", None),
    (
        "hashids.construct.alphabet.whitespace-control",
        Some(Kind::Character),
    ),
    ("hashids.construct.alphabet.max-length", Some(Kind::TooLong)),
    ("hashids.constants", None),
    ("hashids.math", None),
    ("hashids.math.extension", None),
    ("hashids.encode.array-keys", None),
    ("hashids.encode.numeric-string", None),
    ("hashids.encode.coercion", None),
    ("hashids.encode.big", None),
    ("hashids.max-hash-bytes", None),
    ("hashids.decode.trim", Some(Kind::Character)),
    ("hashids.decode.big", None),
    ("hashids.decode.hex.no-marker", None),
    ("hashids.decode.hex.big-typeerror", None),
    ("hashids.shuffle.cache", None),
    ("hashids.multi-byte-split", Some(Kind::Character)),
];

/// Steps that read PHP's protected state and helpers: `src/tests.rs` checks their vectors.
const INTERNAL_OPS: &[&str] = &["inspect", "shuffle", "hash", "unhash", "multi_byte_split"];

/// PHP's `trim()` characters, which it strips from a hash before decoding it.
const TRIMMED: &[char] = &[' ', '\t', '\n', '\r', '\0', '\x0b'];

fn cases(group: &str) -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../conformance/fixtures/cases")
        .join(format!("{group}.json"));
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let file: Value =
        serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    file["cases"]
        .as_array()
        .expect("a case file holds an array of cases")
        .clone()
}

/// One case: its steps, PHP's results and the instances the steps created.
struct Case<'a> {
    group: &'a str,
    id: &'a str,
    ability: &'a str,
    steps: &'a [Value],
    /// Index 0 is unused: `h1` is the setup's instance, later ones come from `construct` steps.
    handles: Vec<Option<Hashids>>,
    /// The step that created each handle; `usize::MAX` for the setup's.
    created: Vec<usize>,
}

impl Case<'_> {
    fn context(&self, step: usize) -> String {
        format!(
            "{}/{} step {step} ({}), ability {}",
            self.group, self.id, self.steps[step]["call"], self.ability
        )
    }

    fn is_diverged(&self) -> bool {
        DIVERGED.iter().any(|(ability, _)| *ability == self.ability)
    }

    /// The configuration error that replaces PHP's behaviour for this case's ability, where there is one.
    fn replacement(&self) -> Option<Kind> {
        DIVERGED
            .iter()
            .find(|(ability, _)| *ability == self.ability)
            .and_then(|(_, kind)| *kind)
    }

    /// The instance a step works on: `h1` by default, a handle name, or `{"$step": n}`.
    fn target(&self, step: usize) -> usize {
        match &self.steps[step]["target"] {
            Value::String(name) => name[1..].parse().expect("a handle name such as h2"),
            Value::Object(reference) => {
                let created =
                    usize::try_from(reference["$step"].as_u64().expect("$step")).expect("a step index");
                (1..self.created.len())
                    .find(|handle| self.created[*handle] == created)
                    .unwrap_or_else(|| {
                        panic!("{}: no handle was created by step {created}", self.context(step))
                    })
            }
            _ => 1,
        }
    }

    fn hashids(&self, step: usize) -> &Hashids {
        let handle = self.target(step);
        self.handles[handle]
            .as_ref()
            .unwrap_or_else(|| panic!("{}: h{handle} wasn't built", self.context(step)))
    }

    /// Notes that a step created the next handle.
    fn created(&mut self, step: usize, handle: Option<Hashids>) {
        self.handles.push(handle);
        self.created.push(step);
    }
}

/// An argument as PHP received it: `{"$step": n}` becomes the value PHP's step `n` returned.
fn argument(case: &Case<'_>, value: &Value) -> Value {
    match value.get("$step") {
        Some(Value::Number(index)) => {
            let index = usize::try_from(index.as_u64().expect("a step index")).expect("a step index");
            case.steps[index]["php"]["ok"].clone()
        }
        _ => value.clone(),
    }
}

/// What PHP's `encode()` was given, as this crate can give it.
#[derive(Debug, PartialEq)]
enum Input {
    Numbers(Vec<u64>),
    /// A negative integer, which this crate refuses with `Error::Negative` and PHP with `''`.
    Negative(Vec<i64>),
    Empty,
    /// PHP accepts it and this crate's types refuse it: a float, `null`, a nested array, or a digit
    /// string with a leading zero or above `u64::MAX`.
    Inexpressible,
}

/// A digit string as this crate can give it. PHP's GMP reads a leading zero as an octal prefix, and
/// BCMath doesn't: both differ from reading it as a decimal number.
fn decimal(text: &str) -> Option<u64> {
    if text.starts_with('0') {
        return (text == "0").then_some(0);
    }
    text.parse()
        .ok()
        .filter(|_| text.bytes().all(|byte| byte.is_ascii_digit()))
}

fn encode_input(args: &[Value]) -> Input {
    // PHP takes one array argument as the list of numbers.
    let list: &[Value] = match args {
        [Value::Array(list)] => list,
        _ => args,
    };
    let mut numbers = Vec::with_capacity(list.len());
    let mut signed = Vec::with_capacity(list.len());
    for value in list {
        let number = match value {
            Value::Number(number) => number.as_u64(),
            Value::String(text) => decimal(text),
            // PHP casts a float with `(string)`: an integral one is its integer.
            Value::Object(fields) if fields.contains_key("php_float") => fields["php_float"]
                .as_str()
                .and_then(|text| text.parse::<f64>().ok())
                .filter(|float| float.fract() == 0.0 && (0.0..=9_007_199_254_740_991.0).contains(float))
                .map(|float| float as u64),
            Value::Bool(true) => Some(1),
            _ => None,
        };
        let Some(number) = number else {
            if let Some(negative) = value.as_i64().filter(|number| *number < 0) {
                signed.push(negative);
                continue;
            }
            return Input::Inexpressible;
        };
        numbers.push(number);
        signed.push(i64::try_from(number).unwrap_or(i64::MAX));
    }
    if numbers.is_empty() && !signed.is_empty() {
        return Input::Negative(signed);
    }
    if signed.iter().any(|number| *number < 0) {
        return Input::Negative(signed);
    }
    if numbers.is_empty() {
        Input::Empty
    } else {
        Input::Numbers(numbers)
    }
}

/// The instance of a `construct` step: `Some(Err)` when this crate rejects the settings, `None` when it
/// can't express them (a negative length, or bytes that aren't UTF-8).
fn build_from(args: &[Value]) -> Option<Result<Hashids, ConfigError>> {
    let text = |value: Option<&Value>, default: &str| match value {
        None => Some(default.to_owned()),
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    };
    let salt = text(args.first(), "")?;
    let alphabet = text(args.get(2), DEFAULT_ALPHABET)?;
    let min_length = match args.get(1) {
        None => Some(0),
        Some(value) => value.as_u64().and_then(|length| usize::try_from(length).ok()),
    }?;
    Some(
        Options::new()
            .salt(salt)
            .min_length(min_length)
            .alphabet(alphabet)
            .build(),
    )
}

/// Whether PHP gave nothing for a call: an empty string, an empty array or an exception.
fn php_rejected(php: &Value) -> bool {
    match php.get("ok") {
        Some(Value::String(text)) => text.is_empty(),
        Some(Value::Array(items)) => items.is_empty(),
        None => php.get("throws").is_some(),
        _ => false,
    }
}

/// PHP's decoded numbers. It gives a number above `PHP_INT_MAX` as a decimal string and the others as
/// integers.
fn php_numbers(php: &Value) -> Option<Vec<u128>> {
    php.as_array()?
        .iter()
        .map(|number| match number {
            Value::Number(number) => number.as_u64().map(u128::from),
            Value::String(text) => text.parse().ok(),
            _ => None,
        })
        .collect()
}

fn run(group: &str) {
    let mut checked = 0;
    let mut left = 0;
    for case in cases(group) {
        let id = case["id"].as_str().expect("a case id");
        let ability = case["ability"].as_str().expect("an ability");
        let setup = &case["setup"];
        let options = Options::new()
            .salt(setup["salt"].as_str().unwrap_or(""))
            .min_length(
                usize::try_from(setup["min_hash_length"].as_u64().unwrap_or(0)).expect("a minimum length"),
            )
            .alphabet(setup["alphabet"].as_str().unwrap_or(DEFAULT_ALPHABET));
        let steps = case["steps"].as_array().expect("steps");
        let mut case = Case {
            group,
            id,
            ability,
            steps,
            handles: vec![
                None,
                Some(options.build().expect("the setup's settings are valid")),
            ],
            created: vec![usize::MAX, usize::MAX],
        };
        let mut skipped = 0;

        for step in 0..case.steps.len() {
            let args = case.steps[step]["args"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let php = &case.steps[step]["php"];
            let call = case.steps[step]["call"].as_str().expect("a call");
            // A construct this crate rejected on purpose leaves no instance for the steps after it.
            if case.handles[case.target(step)].is_none() && call != "construct" {
                assert!(
                    case.is_diverged(),
                    "{}: its instance was rejected",
                    case.context(step)
                );
                skipped += 1;
                continue;
            }
            match call {
                "construct" => match build_from(args) {
                    Some(built @ Ok(_)) => {
                        assert!(php.get("ok").is_some(), "{}: PHP threw {php}", case.context(step));
                        case.created(step, Some(built.expect("built")));
                    }
                    Some(Err(
                        error @ (ConfigError::AlphabetTooShort { .. } | ConfigError::AlphabetSpace),
                    )) => {
                        let message = php["throws"]["message"].as_str().expect("PHP throws too");
                        let agrees = match &error {
                            ConfigError::AlphabetTooShort { .. } => message.contains("at least 16"),
                            ConfigError::AlphabetSpace => message.contains("contain spaces"),
                            _ => false,
                        };
                        assert!(
                            agrees,
                            "{}: {error:?} against PHP's {message:?}",
                            case.context(step)
                        );
                        case.created(step, None);
                    }
                    Some(Err(error)) => {
                        let replacement = case.replacement().unwrap_or_else(|| {
                            panic!("{}: {error:?} where PHP succeeded: {php}", case.context(step))
                        });
                        assert_eq!(
                            Kind::of(&error),
                            replacement,
                            "{}: {error:?} isn't the documented replacement",
                            case.context(step)
                        );
                        case.created(step, None);
                    }
                    None => {
                        // Settings this crate can't express: the compiler is the check.
                        assert!(
                            case.is_diverged(),
                            "{}: settings this crate can't express: {php}",
                            case.context(step)
                        );
                        case.created(step, None);
                        skipped += 1;
                    }
                },
                "encode" => {
                    let args = args
                        .iter()
                        .map(|value| argument(&case, value))
                        .collect::<Vec<_>>();
                    match encode_input(&args) {
                        Input::Numbers(numbers) => match case.hashids(step).encode(&numbers) {
                            Ok(hash) => assert_eq!(php["ok"], Value::String(hash), "{}", case.context(step)),
                            // The one divergence on this path: PHP caps nothing, and returned the hash.
                            Err(Error::TooLong) => {
                                assert_eq!(case.ability, "hashids.max-hash-bytes", "{}", case.context(step));
                                assert!(
                                    php["ok"].as_str().is_some_and(|hash| hash.len() > MAX_HASH_BYTES),
                                    "{}: the hash is too long while PHP gave {php}",
                                    case.context(step)
                                );
                            }
                            Err(error) => panic!("{}: {error} while PHP gave {php}", case.context(step)),
                        },
                        Input::Empty => {
                            assert_eq!(
                                case.hashids(step).encode::<u64>(&[]),
                                Err(Error::Empty),
                                "{}",
                                case.context(step)
                            );
                            assert_eq!(
                                php["ok"],
                                "",
                                "{}: PHP returns an empty string",
                                case.context(step)
                            );
                        }
                        Input::Negative(signed) => {
                            assert_eq!(
                                case.hashids(step).encode(&signed),
                                Err(Error::Negative),
                                "{}",
                                case.context(step)
                            );
                            assert_eq!(
                                php["ok"],
                                "",
                                "{}: PHP returns an empty string for a negative number",
                                case.context(step)
                            );
                        }
                        Input::Inexpressible => {
                            // The compiler refuses it: `encode`'s compile_fail examples. PHP refuses it
                            // too under `encode.invalid`, and takes it under the type divergences.
                            match case.ability {
                                "hashids.encode.invalid" => assert!(
                                    php_rejected(php),
                                    "{}: PHP encoded input it refuses: {php}",
                                    case.context(step)
                                ),
                                "hashids.encode.numeric-string"
                                | "hashids.encode.coercion"
                                | "hashids.encode.big"
                                | "hashids.encode.array-keys" => {}
                                // A case that has PHP make the hash of a number above `u64::MAX`, to
                                // decode it.
                                "hashids.decode.big" => assert!(
                                    php.get("ok").is_some(),
                                    "{}: PHP didn't make the hash this case decodes: {php}",
                                    case.context(step)
                                ),
                                other => panic!(
                                    "{}: input this crate can't express isn't a divergence of {other}",
                                    case.context(step)
                                ),
                            }
                            skipped += 1;
                        }
                    }
                }
                "decode" | "decode_hex" => {
                    let Value::String(hash) = argument(&case, &args[0]) else {
                        // Bytes that aren't UTF-8 aren't a `&str`. PHP rejects them too.
                        assert!(php_rejected(php), "{}: {php}", case.context(step));
                        skipped += 1;
                        continue;
                    };
                    let hashids = case.hashids(step);
                    if call == "decode" {
                        match hashids.decode(&hash) {
                            Ok(numbers) => assert_eq!(
                                Some(
                                    numbers
                                        .iter()
                                        .map(|number| u128::from(*number))
                                        .collect::<Vec<_>>()
                                ),
                                php_numbers(&php["ok"]),
                                "{}: PHP gave {}",
                                case.context(step),
                                php["ok"]
                            ),
                            Err(error) => check_decode_error(&case, step, &hash, error, php),
                        }
                    } else {
                        match hashids.decode_hex(&hash) {
                            Ok(hex) => assert_eq!(php["ok"], Value::String(hex), "{}", case.context(step)),
                            Err(error) => check_decode_error(&case, step, &hash, error, php),
                        }
                    }
                }
                "encode_hex" => {
                    let hex = args[0].as_str().expect("hexadecimal text");
                    // PHP returns `''` for no input and for a character outside the hex digits. The
                    // error says which it is.
                    let expected = if hex.is_empty() {
                        Error::Empty
                    } else {
                        Error::NotHex
                    };
                    match case.hashids(step).encode_hex(hex) {
                        Ok(hash) => assert_eq!(php["ok"], Value::String(hash), "{}", case.context(step)),
                        Err(error @ (Error::Empty | Error::NotHex)) => {
                            assert_eq!(error, expected, "{}: {error}", case.context(step));
                            assert_eq!(php["ok"], "", "{}: {error}", case.context(step));
                        }
                        Err(error) => panic!("{}: {error} while PHP gave {php}", case.context(step)),
                    }
                }
                "new_math" => {
                    case.created(step, None);
                    assert!(case.is_diverged(), "{}", case.context(step));
                    skipped += 1;
                }
                call if INTERNAL_OPS.contains(&call) => skipped += 1,
                _ => {
                    assert!(
                        case.is_diverged(),
                        "{}: a step nothing checked",
                        case.context(step)
                    );
                    skipped += 1;
                }
            }
        }
        checked += case.steps.len() - skipped;
        left += skipped;
    }
    eprintln!("{group}: {checked} steps checked against PHP, {left} left to other checks");
}

/// Why a decode this crate refused is right, given what PHP made of the same hash.
fn check_decode_error(case: &Case<'_>, step: usize, hash: &str, error: Error, php: &Value) {
    let context = case.context(step);
    if hash.len() > MAX_HASH_BYTES {
        // The cap on a hash's length. PHP decodes a hash of any length.
        assert_eq!(
            case.ability, "hashids.max-hash-bytes",
            "{context}: {error} on a hash above the cap"
        );
        assert_eq!(error, Error::TooLong, "{context}: PHP gave {php}");
    } else if php.get("throws").is_some() {
        // PHP throws TypeError when a decoded number above PHP_INT_MAX reaches dechex(). Here the
        // hash has no marker, and nothing throws.
        assert_eq!(
            case.ability, "hashids.decode.hex.big-typeerror",
            "{context}: {error} where PHP throws {php}"
        );
        assert_eq!(php["throws"]["class"], "TypeError", "{context}: PHP throws {php}");
        assert_eq!(error, Error::InvalidHash, "{context}: PHP throws {php}");
    } else if hash.is_empty() {
        assert_eq!(error, Error::Empty, "{context}");
        assert!(php_rejected(php), "{context}: PHP gave {php}");
    } else if php_rejected(php) {
        // PHP gives nothing for a hash whose numbers don't encode back to it.
        assert_eq!(
            error,
            Error::InvalidHash,
            "{context}: {error} where PHP gave nothing"
        );
    } else if hash.trim_matches(|c| TRIMMED.contains(&c)) != hash {
        assert_eq!(
            error,
            Error::InvalidHash,
            "{context}: whitespace around a hash isn't trimmed"
        );
    } else if php["ok"].as_array().is_some_and(|numbers| !numbers.is_empty()) {
        // PHP decodes numbers of any size. This crate returns them up to u64::MAX; above that a canonical
        // hash is out of range, and past u128::MAX it can't be checked.
        assert!(
            matches!(
                case.ability,
                "hashids.decode.big" | "hashids.decode.invalid" | "hashids.encode.big"
            ),
            "{context}: a hash PHP decodes to numbers above u64 under another ability"
        );
        let sizes = php_numbers(&php["ok"]);
        assert!(
            sizes
                .as_ref()
                .is_none_or(|numbers| numbers.iter().any(|number| *number > u64::MAX as u128)),
            "{context}: PHP's numbers fit u64 and this crate refused them: {error}"
        );
        let expected = if sizes.is_some() {
            Error::OutOfRange
        } else {
            Error::InvalidHash
        };
        assert_eq!(error, expected, "{context}: PHP returned {php}");
    } else {
        // A hash of numbers that didn't come from encode_hex(): PHP drops each number's first hex
        // digit. The hash decodes as numbers, and one of them lacks the marker.
        assert!(case.is_diverged(), "{context}: {error} while PHP gave {php}");
        assert_eq!(error, Error::InvalidHash, "{context}");
        let numbers = case
            .hashids(step)
            .decode(hash)
            .unwrap_or_else(|error| panic!("{context}: the hash doesn't decode as numbers: {error}"));
        assert!(
            numbers.iter().enumerate().any(|(index, &number)| {
                number == 0 || {
                    let digits = number.ilog(16) as usize + 1;
                    // No marker in front; or a marker without the chunk's full 12 digits, which
                    // every chunk but the last has.
                    !(2..=13).contains(&digits)
                        || number >> (4 * (digits - 1)) != 1
                        || (index + 1 < numbers.len() && digits != 13)
                }
            }),
            "{context}: every number carries the marker"
        );
    }
}

#[test]
fn construct() {
    run("construct");
}

#[test]
fn encode() {
    run("encode");
}

#[test]
fn decode() {
    run("decode");
}

#[test]
fn hex() {
    run("hex");
}

#[test]
fn helpers() {
    run("helpers");
}

/// [`DIVERGED`] and `parity.toml` name the same library abilities.
#[test]
fn diverged_matches_parity_toml() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../parity.toml");
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let table: toml::Value =
        toml::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let in_toml: BTreeSet<String> = table["ability"]
        .as_array()
        .expect("`[[ability]]` rows")
        .iter()
        .filter(|row| row["status"].as_str() == Some("diverged"))
        .filter_map(|row| row["id"].as_str())
        .filter(|id| id.starts_with("hashids."))
        .map(str::to_owned)
        .collect();
    let here: BTreeSet<String> = DIVERGED
        .iter()
        .map(|(ability, _)| (*ability).to_owned())
        .collect();
    assert_eq!(here, in_toml);
}
