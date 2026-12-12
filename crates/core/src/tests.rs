//! The public API against PHP's results: what `crates/core/tests/conformance.rs` can't reach, and
//! every deliberate difference from PHP, each named for its row in `parity.toml`.

use std::{fs, path::PathBuf};

use crate::{ConfigError, DEFAULT_ALPHABET, Error, Hashids, MAX_HASH_BYTES, Options};

/// PHP's results for a group, from the fixtures the pinned PHP image generated.
fn php(group: &str, id: &str) -> Vec<serde_json::Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../conformance/fixtures/cases")
        .join(format!("{group}.json"));
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let file: serde_json::Value = serde_json::from_str(&text).unwrap();
    file["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .find(|case| case["id"] == id)
        .unwrap_or_else(|| panic!("no case {id} in {group}"))["steps"]
        .as_array()
        .expect("steps")
        .clone()
}

fn ok(step: &serde_json::Value) -> String {
    step["php"]["ok"]
        .as_str()
        .expect("PHP returned a string")
        .to_owned()
}

/// The error PHP's package would raise too, or this crate's replacement for it.
fn rejected(options: Options) -> ConfigError {
    match options.build() {
        Ok(_) => panic!("the settings were accepted"),
        Err(error) => error,
    }
}

// ------------------------------------------------------------------------------------------------ errors

#[test]
fn errors_name_their_cause() {
    let hashids = Hashids::default();
    assert_eq!(hashids.encode::<u64>(&[]), Err(Error::Empty));
    assert_eq!(hashids.encode(&[-1_i32]), Err(Error::Negative));
    assert_eq!(hashids.encode_one(1_i64 - 2), Err(Error::Negative));
    assert_eq!(hashids.encode_hex(""), Err(Error::Empty));
    assert_eq!(hashids.encode_hex("z"), Err(Error::NotHex));
    assert_eq!(hashids.decode(""), Err(Error::Empty));
    assert_eq!(hashids.decode_hex(""), Err(Error::Empty));
    assert_eq!(
        hashids.decode_one::<u64>("o2fXhV"),
        Err(Error::CountMismatch {
            expected: 1,
            found: 3
        })
    );
    assert_eq!(hashids.decode_one::<u64>("z"), Err(Error::InvalidHash));
    assert_eq!(
        hashids.decode_one::<i64>("AOo9Ql5nQR1VO"),
        Err(Error::OutOfRange),
        "u64::MAX doesn't fit an i64 id"
    );
    assert_eq!(hashids.decode_one::<u8>("jR"), Ok(1));
    assert_eq!(
        hashids.decode_one::<u8>(&hashids.encode_one(300_u32).unwrap()),
        Err(Error::OutOfRange),
        "300 doesn't fit a u8"
    );
}

#[test]
fn every_number_type_encodes_the_same() {
    let hashids = Hashids::new("my salt").unwrap();
    for hash in [
        hashids.encode(&[1_u8, 2, 3]).unwrap(),
        hashids.encode(&[1_u16, 2, 3]).unwrap(),
        hashids.encode(&[1_u32, 2, 3]).unwrap(),
        hashids.encode(&[1_u64, 2, 3]).unwrap(),
        hashids.encode(&[1_usize, 2, 3]).unwrap(),
        hashids.encode(&[1_i8, 2, 3]).unwrap(),
        hashids.encode(&[1_i16, 2, 3]).unwrap(),
        hashids.encode(&[1_i32, 2, 3]).unwrap(),
        hashids.encode(&[1_i64, 2, 3]).unwrap(),
        hashids.encode(&[1_isize, 2, 3]).unwrap(),
    ] {
        assert_eq!(hash, "1dSoHw");
    }
    assert_eq!(hashids.encode_one(u64::MAX).unwrap(), "my27NWK8NOV9y");
}

// ------------------------------------------------------------------------------- configuration errors

#[test]
fn php_configuration_errors_keep_php_messages() {
    for (alphabet, unique) in [
        ("", 0),
        ("1234567890", 10),
        ("1234567890abcdeeeeeeeeeee", 15),
        ("áàãăâeéèêiíìĩoó", 15),
    ] {
        assert_eq!(
            rejected(Options::new().alphabet(alphabet)),
            ConfigError::AlphabetTooShort { unique }
        );
    }
    assert_eq!(
        rejected(Options::new().alphabet("a cdefghijklmnopqrstuvwxyz")),
        ConfigError::AlphabetSpace
    );
    assert_eq!(
        rejected(Options::new().alphabet("1234567890abc f")),
        ConfigError::AlphabetTooShort { unique: 15 },
        "PHP counts the space as a character: fifteen is too few"
    );
    assert_eq!(
        rejected(Options::new().alphabet("1234567890abcd f")),
        ConfigError::AlphabetSpace,
        "sixteen unique characters, then the space"
    );
    assert_eq!(
        ConfigError::AlphabetTooShort { unique: 10 }.to_string(),
        "the alphabet has 10 unique characters; at least 16 are needed"
    );
    assert_eq!(
        ConfigError::AlphabetSpace.to_string(),
        "the alphabet contains a space"
    );
}

#[test]
fn min_length_above_1024_is_rejected() {
    // PHP stores any length and pads every hash to it.
    assert!(Options::new().min_length(1024).build().is_ok());
    assert_eq!(
        rejected(Options::new().min_length(1025)),
        ConfigError::MinLengthTooLarge { min_length: 1025 }
    );
    assert_eq!(
        rejected(Options::new().min_length(1_000_000)),
        ConfigError::MinLengthTooLarge {
            min_length: 1_000_000
        }
    );
    let hashids = Options::new().min_length(1000).build().unwrap();
    let hash = hashids.encode(&[1, 2, 3]).unwrap();
    assert_eq!(hash.chars().count(), 1000);
    assert_eq!(hashids.decode(&hash).unwrap(), [1, 2, 3]);
}

#[test]
fn alphabet_above_256_unique_is_rejected() {
    let wide: String = ('\u{100}'..'\u{300}').collect();
    assert_eq!(wide.chars().count(), 512);
    assert!(
        Options::new()
            .alphabet(wide.chars().take(256).collect::<String>())
            .build()
            .is_ok()
    );
    assert_eq!(
        rejected(Options::new().alphabet(wide.chars().take(257).collect::<String>())),
        ConfigError::AlphabetTooLong { unique: 257 }
    );
    let alphabet = format!("{}{}", "\u{100}".repeat(1024), wide);
    assert_eq!(
        rejected(Options::new().alphabet(alphabet)),
        ConfigError::AlphabetTooLong { unique: 512 }
    );
    let spaced = format!("{wide} ");
    assert_eq!(
        rejected(Options::new().alphabet(spaced)),
        ConfigError::AlphabetSpace
    );
}

#[test]
fn alphabet_with_whitespace_or_control_is_rejected() {
    for character in ['\t', '\r', '\0', '\x0b', '\x0c', '\u{a0}', '\u{85}', '\u{2028}'] {
        assert_eq!(
            rejected(Options::new().alphabet(format!("abcdefghijklm{character}op"))),
            ConfigError::AlphabetCharacter { character }
        );
    }
    // An emoji and other symbols are fine, and PHP's `multiByteSplit` counts them as one character.
    let hashids = Options::new().alphabet("abcdefghijklm😀op").build().unwrap();
    assert_eq!(hashids.encode(&[1, 2]).unwrap(), "gjfl");
}

#[test]
fn salt_with_line_feed_is_rejected() {
    for salt in ["\n", "\na", "a\n", "a\nb", "a\r\nb"] {
        assert!(
            matches!(Hashids::new(salt), Err(ConfigError::SaltLineFeed)),
            "{salt:?}"
        );
    }
    // PHP accepts the first two with hashes that depend on a regular-expression defect, and crashes
    // on the rest.
    assert!(Hashids::new("a\rb").is_ok());
    assert!(Hashids::new("a\tb").is_ok());
    assert!(Hashids::new("a\0b").is_ok());
}

#[test]
fn text_is_utf8_by_type_so_phps_encoding_guess_has_no_equivalent() {
    // PHP guesses the encoding of bytes that aren't UTF-8 and turns each bad byte into a question
    // mark, which changes every hash made with that salt. A `&str` can't hold those bytes: the
    // compile_fail example on `Hashids::new` is that check. What can be checked here is that PHP's
    // replacement salt gives PHP's hash.
    let steps = php("construct", "salt-invalid-utf8-latin1");
    let salt = steps[2]["php"]["ok"]["salt"].as_str().unwrap();
    assert_eq!(salt, "caf?");
    assert_eq!(
        Hashids::new(salt).unwrap().encode_one(1_u32).unwrap(),
        ok(&steps[3])
    );
    // It isn't the hash of the text those bytes were meant to be.
    assert_ne!(
        Hashids::new("café").unwrap().encode_one(1_u32).unwrap(),
        ok(&steps[3])
    );
}

// ----------------------------------------------------------------------------------- limits and safety

#[test]
fn debug_hides_the_salt_and_the_tables_derived_from_it() {
    let hashids = Hashids::new("secret-salt").unwrap();
    let shown = format!("{hashids:?} {hashids:?}");
    assert!(!shown.contains("secret-salt"));
    assert!(shown.contains("min_length: 0"));
    assert!(shown.contains("alphabet_len: 44"));
    let options = Options::new()
        .salt("secret-salt")
        .min_length(8)
        .alphabet("0123456789abcdef");
    let shown = format!("{options:?}");
    assert!(!shown.contains("secret-salt"));
    assert!(shown.contains("<redacted>"));
    assert!(shown.contains("min_length: 8"));
    assert!(shown.contains("0123456789abcdef"));
}

#[test]
fn a_hash_is_at_most_4096_bytes() {
    let hashids = Hashids::default();
    let longest = "0".repeat(4096);
    assert_eq!(hashids.decode(&longest), Err(Error::InvalidHash));
    assert_eq!(hashids.decode(&format!("{longest}0")), Err(Error::TooLong));
    let many: Vec<u64> = (1..=2000).collect();
    assert_eq!(hashids.encode(&many), Err(Error::TooLong));
    let fits: Vec<u64> = (1..=1000).collect();
    let hash = hashids.encode(&fits).unwrap();
    assert!(hash.len() <= 4096);
    assert_eq!(hashids.decode(&hash).unwrap(), fits);
    // The exact fit: 2048 numbers make 4096 bytes, one lottery character and one separator each.
    let exact: Vec<u64> = vec![0; MAX_HASH_BYTES / 2];
    let hash = hashids.encode(&exact).unwrap();
    assert_eq!(hash.len(), MAX_HASH_BYTES);
    assert_eq!(hashids.decode(&hash).unwrap(), exact);
    // One number more can't fit, and the size is refused before any number is read: a negative
    // number among them would otherwise be the error.
    assert_eq!(
        hashids.encode(&vec![0_u64; MAX_HASH_BYTES / 2 + 1]),
        Err(Error::TooLong)
    );
    assert_eq!(
        hashids.encode(&vec![-1_i32; 100_000]),
        Err(Error::TooLong),
        "the size is refused before the numbers are read"
    );
    assert_eq!(
        hashids.encode_hex(&"f".repeat(12 * (MAX_HASH_BYTES / 2 + 1))),
        Err(Error::TooLong)
    );
    // The size comes before the digits: an invalid character after too many chunks reads as `TooLong`.
    assert_eq!(
        hashids.encode_hex(&format!("{}!", "f".repeat(12 * (MAX_HASH_BYTES / 2 + 1)))),
        Err(Error::TooLong),
        "the size is refused before the digits are read"
    );
    // Four-byte characters pad to the same byte limit: 1024 characters of 4 bytes.
    let wide = Options::new()
        .min_length(1024)
        .alphabet("😀😃😄😁😆😅🤣😂🙂🙃😉😊😇🥰😍🤩😘😗😙😚🥲")
        .build()
        .unwrap();
    let hash = wide.encode_one(1_u32).unwrap();
    assert_eq!(hash.chars().count(), 1024);
    assert_eq!(hash.len(), 4096);
    assert_eq!(wide.decode_one::<u32>(&hash), Ok(1));
}

/// A smoke test, not a proof. The bounds are structural, and `a_hash_is_at_most_4096_bytes` names
/// them; this only catches a pass over a whole oversized input.
#[test]
fn a_hostile_hash_is_answered_quickly() {
    let hashids = Hashids::default();
    for hash in [
        "f".repeat(4096),
        format!("j{}", "f".repeat(4095)),
        "j".to_owned() + &"0".repeat(4095),
        "a".repeat(4096),
        "jz".repeat(2048),
        // 4095 bytes: at the cap, and over the wide-character table.
        "já".repeat(1365),
    ] {
        assert!(hashids.decode(&hash).is_err(), "{} bytes", hash.len());
    }
    // The heaviest success: as many numbers as fit.
    let hash = hashids.encode(&vec![0_u64; MAX_HASH_BYTES / 2]).unwrap();
    assert_eq!(hashids.decode(&hash).unwrap(), vec![0_u64; MAX_HASH_BYTES / 2]);

    // A hash far above the cap must not be read: it takes about as long as one at the cap. The
    // clock is wall time, which a loaded machine stretches for both sides alike, so each side takes
    // its fastest run.
    let at_cap = "f".repeat(4096);
    let far_above = "f".repeat(1 << 20);
    assert_eq!(hashids.decode(&far_above), Err(Error::TooLong));
    let fastest = |hash: &str| {
        (0..20)
            .map(|_| {
                let started = std::time::Instant::now();
                let _ = std::hint::black_box(&hashids).decode(std::hint::black_box(hash));
                started.elapsed()
            })
            .min()
            .expect("a run")
    };
    let at_cap_time = fastest(&at_cap);
    let far_above_time = fastest(&far_above);
    assert!(
        far_above_time < at_cap_time * 20 + std::time::Duration::from_millis(5),
        "a hash at the cap took {at_cap_time:?}, one of 1 MiB took {far_above_time:?}"
    );
}

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn a_value_is_immutable_and_shareable() {
    assert_send_sync::<Hashids>();
    let hashids = Hashids::new("my salt").unwrap();
    let thread = std::thread::spawn(move || hashids.encode(&[1, 2, 3]).unwrap());
    assert_eq!(thread.join().unwrap(), "1dSoHw");
}

// ---------------------------------------------------------------------- deliberate differences

#[test]
fn digit_strings_are_not_input() {
    // PHP takes digit strings; with GMP, a leading zero makes them octal.
    let hashids = Hashids::default();
    let steps = php("encode", "numeric-string");
    assert_eq!(hashids.encode(&[123_u32]).unwrap(), ok(&steps[0]));
    assert_eq!(ok(&steps[0]), ok(&steps[1]));
    let steps = php("encode", "numeric-string-int-max");
    assert_eq!(hashids.encode_one(i64::MAX).unwrap(), ok(&steps[0]));
    let steps = php("encode", "numeric-string-leading-zeros");
    assert_eq!(hashids.encode_one(1_u32).unwrap(), ok(&steps[0]), "'01' is 1");
    // '010' is 8 for GMP and 10 for BCMath: PHP's two backends disagree on it.
    let octal = hashids.encode_one(8_u32).unwrap();
    let decimal = hashids.encode_one(10_u32).unwrap();
    assert!(ok(&steps[2]) == octal || ok(&steps[2]) == decimal);
}

#[test]
fn php_casts_integral_floats_and_true_to_one() {
    // PHP casts with `(string)`: 1.0 and true encode 1. The values it can't encode (1.5, false,
    // `null`, strings with letters) have no integer here to begin with: `encode`'s compile_fail
    // examples are that check.
    let hashids = Hashids::default();
    for (id, number) in [
        ("float-integral", 1_u32),
        ("float-exponent", 1000_u32),
        ("bool-true", 1_u32),
    ] {
        let steps = php("encode", id);
        assert_eq!(hashids.encode_one(number).unwrap(), ok(&steps[0]), "{id}");
    }
}

#[test]
fn an_array_argument_is_the_list_of_numbers() {
    let hashids = Hashids::default();
    for id in [
        "array-single-argument",
        "array-of-strings",
        "array-mixed",
        "variadic-strings",
        "default-one-two-three",
    ] {
        assert_eq!(
            hashids.encode(&[1_u32, 2, 3]).unwrap(),
            ok(&php("encode", id)[0]),
            "{id}"
        );
    }
    assert_eq!(ok(&php("encode", "array-empty")[0]), "");
    assert_eq!(ok(&php("encode", "no-arguments")[0]), "");
    assert_eq!(ok(&php("encode", "nested-arrays")[0]), "");
}

#[test]
fn slices_have_no_keys_to_use_as_positions() {
    // PHP's encode([5 => 1, 2 => 2]) uses the array's keys where this crate has indices.
    let steps = php("encode", "array-keys-sparse");
    assert_eq!(ok(&steps[1]), Hashids::default().encode(&[1, 2]).unwrap());
    assert_ne!(ok(&steps[0]), ok(&steps[1]));
}

#[test]
fn numbers_above_u64_are_out_of_range_or_invalid() {
    let hashids = Hashids::default();
    // PHP returns numbers above PHP_INT_MAX as strings, of any size.
    let steps = php("encode", "int-max-plus-one-then-one");
    assert_eq!(hashids.decode(&ok(&steps[0])).unwrap(), [1_u64 << 63, 1]);
    let steps = php("decode", "u64-max-hash");
    assert_eq!(
        hashids.decode(steps[0]["args"][0].as_str().unwrap()).unwrap(),
        [u64::MAX]
    );
    let steps = php("decode", "above-u64-max");
    assert_eq!(hashids.decode(&ok(&steps[0])), Err(Error::OutOfRange));
    let steps = php("decode", "128-bit-hash");
    assert_eq!(
        hashids.decode(&ok(&steps[0])),
        Err(Error::OutOfRange),
        "u128::MAX still checks"
    );
    let steps = php("decode", "above-128-bit");
    assert_eq!(hashids.decode(&ok(&steps[0])), Err(Error::InvalidHash));
    let steps = php("decode", "40-digits-hash");
    assert_eq!(hashids.decode(&ok(&steps[0])), Err(Error::InvalidHash));
    let steps = php("decode", "long-garbage");
    assert_eq!(
        hashids.decode(steps[0]["args"][0].as_str().unwrap()),
        Err(Error::InvalidHash)
    );
}

#[test]
fn the_separator_of_a_big_number_follows_php() {
    // PHP's native `%` reads a number above PHP_INT_MAX as PHP_INT_MAX when it picks the separator.
    let hashids = Hashids::default();
    for id in [
        "int-max-then-one",
        "int-max-plus-one-then-one",
        "u64-max-then-one",
        "one-then-u64-max",
        "u64-max-first-middle-last",
        "u64-max",
        "int-max-hash",
        "int-max-plus-one-hash",
    ] {
        let steps = php(if id.ends_with("hash") { "decode" } else { "encode" }, id);
        let hash = ok(&steps[0]);
        let numbers: Vec<u64> = steps.last().unwrap()["php"]["ok"]
            .as_array()
            .unwrap()
            .iter()
            .map(|number| match number {
                serde_json::Value::Number(number) => number.as_u64().unwrap(),
                serde_json::Value::String(text) => text.parse().unwrap(),
                _ => panic!("{id}"),
            })
            .collect();
        assert_eq!(hashids.encode(&numbers).unwrap(), hash, "{id}");
        assert_eq!(hashids.decode(&hash).unwrap(), numbers, "{id}");
    }
}

#[test]
fn whitespace_around_a_hash_is_not_trimmed() {
    let hashids = Hashids::default();
    for hash in [
        "  jR  ",
        "\tjR\t",
        "jR\n",
        "\rjR",
        "jR\0",
        "\x0bjR\x0b",
        " \t\n\r\0\x0bjR\x0b\0\r\n\t ",
        "\u{a0}jR",
        "\u{2003}jR",
        "\u{200b}jR",
    ] {
        assert_eq!(hashids.decode(hash), Err(Error::InvalidHash), "{hash:?}");
        assert_eq!(hashids.decode_hex(hash), Err(Error::InvalidHash), "{hash:?}");
    }
    // PHP's round trip breaks when the alphabet holds such a character: that's why it's rejected.
    assert_eq!(
        rejected(Options::new().min_length(6).alphabet("\tabcdefghijklmnop")),
        ConfigError::AlphabetCharacter { character: '\t' }
    );
}

#[test]
fn decode_hex_requires_the_marker_php_drops() {
    let hashids = Hashids::default();
    // PHP's decodeHex(encode(47)) is "f": it drops each number's first hex digit without looking.
    assert_eq!(
        hashids.decode_hex(&hashids.encode_one(47_u32).unwrap()),
        Err(Error::InvalidHash)
    );
    assert_eq!(
        hashids.decode_hex("gY"),
        Err(Error::InvalidHash),
        "encode(0) is '' for PHP"
    );
    assert_eq!(
        hashids.decode_hex("Ewi5"),
        Err(Error::InvalidHash),
        "the hash of [31, 31] reads as ff"
    );
    assert_eq!(
        hashids.decode_hex(&hashids.encode(&[0x1ab_u32, 0x1cd]).unwrap()),
        Err(Error::InvalidHash)
    );
    assert_eq!(hashids.decode_hex("f"), Err(Error::InvalidHash));
    assert_eq!(
        hashids.decode_hex(&hashids.encode_one(u64::MAX).unwrap()),
        Err(Error::InvalidHash),
        "PHP throws a TypeError"
    );
    assert_eq!(hashids.decode_hex("wpVL4j9g").unwrap(), "deadbeef");
    assert_eq!(hashids.decode_hex("R06yBJyQMEh7").unwrap(), "0000000000000");
    assert_eq!(hashids.decode_hex("l7PR1M").unwrap(), "abcdef");
}

#[test]
fn invalid_input_is_an_error_not_an_empty_result() {
    let hashids = Hashids::default();
    assert_eq!(hashids.decode("f"), Err(Error::InvalidHash));
    assert_eq!(hashids.decode("0"), Err(Error::InvalidHash));
    assert_eq!(hashids.decode(" "), Err(Error::InvalidHash));
    for hash in [
        "ajRb",
        "ajR",
        "jRa",
        "a",
        "j!R",
        "j_R",
        "j-R",
        "jéR",
        "k0gW",
        "J0gW",
        "o2faXhV",
        "r912Gwjo8KRjYc8",
    ] {
        assert_eq!(hashids.decode(hash), Err(Error::InvalidHash), "{hash}");
    }
    assert_eq!(hashids.decode_hex("f"), Err(Error::InvalidHash));
    assert_eq!(hashids.encode_hex("0x1f"), Err(Error::NotHex));
    assert_eq!(hashids.encode_hex("de ad"), Err(Error::NotHex));
    assert_eq!(hashids.encode_hex("ff\n"), Err(Error::NotHex));
    assert_eq!(hashids.encode_hex("ｆ"), Err(Error::NotHex));
}

#[test]
fn the_minimum_length_applies_to_decoding_too() {
    // PHP encodes 0 as gY at length 0; a length-3 instance rejects gY.
    let short = Options::new().min_length(3).build().unwrap();
    assert_eq!(short.decode("gY"), Err(Error::InvalidHash));
    assert_eq!(short.decode("jR"), Err(Error::InvalidHash));
    assert_eq!(short.encode_one(1_u32).unwrap(), "ejR");
    assert_eq!(short.decode_one::<u32>("ejR"), Ok(1));
    // A padded hash doesn't decode on an instance without that minimum.
    let padded = Options::new().min_length(10).build().unwrap();
    let hash = padded.encode_one(1_u32).unwrap();
    assert_eq!(hash, "VolejRejNm");
    assert_eq!(Hashids::default().decode(&hash), Err(Error::InvalidHash));
    assert_eq!(padded.decode_one::<u32>(&hash), Ok(1));
}

#[test]
fn php_divisors_shape_guards_and_separators() {
    // PHP exposes GUARD_DIV (12) and SEP_DIV (3.5); here they stay private and show in the tables.
    let default = Hashids::default();
    assert_eq!(default.min_length(), 0);
    assert_eq!(default.encode(&[1_u32, 2, 3]).unwrap(), "o2fXhV");
    // Sixteen characters with all fourteen separators: PHP takes the guard from the separators.
    let tiny = Options::new().alphabet("cCsSfFhHuUiItT01").build().unwrap();
    assert_eq!(
        tiny.encode(&(1..=10).collect::<Vec<_>>()).unwrap(),
        "10h10i00s100t010u110C000F1000H0110I1010"
    );
    assert_eq!(
        tiny.decode("10h10i00s100t010u110C000F1000H0110I1010").unwrap(),
        (1..=10).collect::<Vec<u64>>()
    );
    let padded = Options::new()
        .salt("abc")
        .min_length(23)
        .alphabet("cfhistuCFHISTU01")
        .build()
        .unwrap();
    assert_eq!(padded.encode(&[0_u32, 1, 2]).unwrap(), "0101010h00C0S10h1010101");
    // Without separator characters, PHP takes ceil(16 / 3.5) = 5 separators from the alphabet.
    let plain = Options::new().alphabet("abdegjklmnopqrvw").build().unwrap();
    assert_eq!(plain.encode(&[1_u32, 2, 3]).unwrap(), "qqbmdl");
    assert_eq!(
        Options::new()
            .alphabet("0123456789abdegj")
            .build()
            .unwrap()
            .encode(&[1_u32, 2, 3])
            .unwrap(),
        "dj1e28"
    );
}

#[test]
fn arithmetic_needs_no_math_extension() {
    // PHP picks GMP, then BCMath, and throws without either.
    let hashids = Hashids::new("this is my salt").unwrap();
    for (number, hash) in [
        (2147483647_u64, "ykJWW1g"),
        (4294967295, "j4r6j8Y"),
        (i64::MAX as u64, "jvNx4BjM5KYjv"),
        (u64::MAX, "zXVjmzBamYlqX"),
    ] {
        assert_eq!(hashids.encode_one(number).unwrap(), hash);
        assert_eq!(hashids.decode_one::<u64>(hash), Ok(number));
    }
}

#[test]
fn options_fill_defaults_like_the_factory() {
    let hashids = Options::default().build().unwrap();
    assert_eq!(hashids.encode_one(1_u32).unwrap(), "jR");
    let hashids = Options {
        salt: String::from("my salt"),
        ..Options::default()
    }
    .build()
    .unwrap();
    assert_eq!(hashids.encode_one(42_u32).unwrap(), "0m");
    assert_eq!(hashids.encode_hex("deadbeef").unwrap(), "6ebd09AX");
    assert_eq!(hashids.min_length(), 0);
    assert_eq!(DEFAULT_ALPHABET.len(), 62);
}

#[test]
fn hex_vectors_match_php() {
    let hashids = Hashids::default();
    for (hex, hash, round_trip) in [
        ("deadbeef", "wpVL4j9g", "deadbeef"),
        (
            "ABCDDD6666DDEEEEEEEEE",
            "47JWg0kv4VU0G2KBO2",
            "abcddd6666ddeeeeeeeee",
        ),
        (
            "507f1f77bcf86cd799439011",
            "y42LW46J9luq3Xq9XMly",
            "507f1f77bcf86cd799439011",
        ),
        (
            "abcdef123456abcdef123456abcdef123456",
            "wBlnMA23NLIQDgw7XxErc2mlNyAjpw",
            "abcdef123456abcdef123456abcdef123456",
        ),
        ("0", "BX", "0"),
        ("0000000000000", "R06yBJyQMEh7", "0000000000000"),
        ("0123456789ab", "lmRNnvOR17", "0123456789ab"),
        ("0123456789abc", "X0Q2E76QW5fV", "0123456789abc"),
    ] {
        let encoded = hashids.encode_hex(hex).unwrap();
        assert_eq!(encoded, hash, "{hex}");
        assert_eq!(hashids.decode_hex(&encoded).unwrap(), round_trip, "{hex}");
    }
}
