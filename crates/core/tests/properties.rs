//! Properties that must hold for any input. The conformance cases are PHP's vectors; these go past
//! them with deterministic pseudo-random input, so a failure repeats.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use laravel_rust_hashids_core::{DEFAULT_ALPHABET, Error, Hashids, MAX_HASH_BYTES, Options};

/// SplitMix64: small and good enough to pick test input.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    /// A string of `length` characters, each picked from `alphabet`.
    fn string(&mut self, alphabet: &[char], length: usize) -> String {
        (0..length)
            .map(|_| alphabet[self.below(alphabet.len() as u64) as usize])
            .collect()
    }
}

const SALTS: [&str; 5] = [
    "",
    "my salt",
    "áéîõü",
    "0123456789abcdef",
    "a longer salt, with punctuation!?",
];
const ALPHABETS: [&str; 4] = [
    DEFAULT_ALPHABET,
    "0123456789abcdef",
    "零0一1二2三3四4五5六6七7七8八9九😀😃😄",
    "xzal86grmb4jhysfoqp3we7291kuct5iv0nd",
];

/// Every setting the pseudo-random stream picks has to be valid.
fn settings(rng: &mut Rng) -> Options {
    Options::new()
        .salt(SALTS[rng.below(SALTS.len() as u64) as usize])
        .min_length([0, 1, 8, 30, 1024][rng.below(5) as usize])
        .alphabet(ALPHABETS[rng.below(ALPHABETS.len() as u64) as usize])
}

fn numbers(rng: &mut Rng) -> Vec<u64> {
    (0..1 + rng.below(60))
        .map(|_| match rng.below(5) {
            0 => 0,
            1 => rng.below(1_000),
            2 => rng.next(),
            3 => u64::MAX - rng.below(3),
            _ => rng.below(1 << 32),
        })
        .collect()
}

#[test]
fn every_hash_decodes_back_to_its_numbers() {
    let mut rng = Rng(0x5EED_1234);
    for _ in 0..400 {
        let hashids = settings(&mut rng).build().unwrap();
        let numbers = numbers(&mut rng);
        let hash = hashids.encode(&numbers).unwrap();
        assert_eq!(hashids.decode(&hash).as_ref(), Ok(&numbers), "{hash:?}");
        assert!(hash.chars().count() >= hashids.min_length(), "{hash:?}");
        assert!(hash.len() <= MAX_HASH_BYTES, "{hash:?}");
        match hashids.decode_one::<u64>(&hash) {
            Ok(one) => {
                let [only] = numbers[..] else {
                    panic!("{hash:?} holds several numbers and decodes as one");
                };
                assert_eq!(one, only);
            }
            Err(Error::CountMismatch {
                expected: 1, found, ..
            }) => {
                assert_eq!(found, numbers.len(), "{hash:?}");
                assert!(numbers.len() > 1, "{hash:?}");
            }
            other => panic!("{hash:?} of {numbers:?} decodes as {other:?}"),
        }
        let [one] = numbers[..] else {
            continue;
        };
        if one > i64::MAX as u64 {
            assert_eq!(hashids.decode_one::<i64>(&hash), Err(Error::OutOfRange));
        } else {
            assert_eq!(hashids.decode_one::<i64>(&hash), Ok(one as i64));
        }
    }
}

#[test]
fn an_edited_hash_never_decodes_to_the_numbers_of_the_hash_it_came_from() {
    let mut rng = Rng(0xABCD_EF01);
    let everything: Vec<char> = DEFAULT_ALPHABET.chars().chain("á \t\n\r\0😀!".chars()).collect();
    for _ in 0..300 {
        let hashids = settings(&mut rng).build().unwrap();
        let numbers = numbers(&mut rng);
        let hash = hashids.encode(&numbers).unwrap();
        let characters: Vec<char> = hash.chars().collect();
        let edited = match rng.below(6) {
            // One character replaced.
            0 => {
                let mut edited = characters.clone();
                let index = rng.below(edited.len() as u64) as usize;
                edited[index] = everything[rng.below(everything.len() as u64) as usize];
                edited
            }
            // Two neighbours swapped.
            1 => {
                let mut edited = characters.clone();
                let index = rng.below(edited.len().saturating_sub(1) as u64) as usize;
                edited.swap(index, index + 1);
                edited
            }
            // A character removed.
            2 => {
                let mut edited = characters.clone();
                let index = rng.below(edited.len() as u64) as usize;
                edited.remove(index);
                edited
            }
            // A character added anywhere.
            3 => {
                let mut edited = characters.clone();
                let index = rng.below(edited.len() as u64 + 1) as usize;
                edited.insert(index, everything[rng.below(everything.len() as u64) as usize]);
                edited
            }
            // Whitespace around it.
            4 => {
                let mut edited = vec![[' ', '\t', '\n'][rng.below(3) as usize]];
                edited.extend(characters.iter().copied());
                edited.push([' ', '\r', '\0'][rng.below(3) as usize]);
                edited
            }
            // The case of a letter flipped.
            _ => characters
                .iter()
                .flat_map(|character| {
                    let mut upper = character.to_uppercase();
                    let mut lower = character.to_lowercase();
                    match (upper.next(), lower.next(), upper.next(), lower.next()) {
                        (Some(upper), Some(lower), None, None) if upper != lower => {
                            Some(if rng.below(2) == 0 { upper } else { lower })
                        }
                        _ => Some(*character),
                    }
                })
                .collect(),
        };
        let edited: String = edited.into_iter().collect();
        if edited == hash {
            continue;
        }
        match hashids.decode(&edited) {
            Ok(decoded) => assert_ne!(decoded, numbers, "{edited:?} came from {hash:?}"),
            Err(error) => assert!(
                matches!(
                    error,
                    Error::InvalidHash | Error::OutOfRange | Error::TooLong | Error::Empty
                ),
                "{edited:?}: {error}"
            ),
        }
    }
}

#[test]
fn no_input_makes_decode_panic() {
    let mut rng = Rng(0xDEAD_BEEF);
    let hostile: Vec<char> = DEFAULT_ALPHABET
        .chars()
        .chain("cfhistuCFHISTUabdeáé\u{a0}\u{2028}\u{200b}\t\n\r\0\x0b\x7f😀".chars())
        .collect();
    let hashids = [
        Hashids::default(),
        Options::new().min_length(1024).build().unwrap(),
        Options::new()
            .min_length(8)
            .alphabet(ALPHABETS[2])
            .build()
            .unwrap(),
    ];
    for _ in 0..3_000 {
        let hashids = &hashids[rng.below(hashids.len() as u64) as usize];
        let length = match rng.below(10) {
            0 => 0,
            1 => rng.below(4),
            2 => 4090 + rng.below(10),
            3 => 4100 + rng.below(2_000),
            _ => rng.below(200),
        };
        let hash = rng.string(&hostile, length as usize);
        let _ = hashids.decode(&hash);
        let _ = hashids.decode_hex(&hash);
        let _ = hashids.decode_one::<u64>(&hash);
        let _ = hashids.decode_one::<i8>(&hash);
    }
}

#[test]
fn oversized_input_is_refused_whatever_it_holds() {
    let hashids = Hashids::default();
    let mut rng = Rng(7);
    for _ in 0..50 {
        let count = MAX_HASH_BYTES / 2 + 1 + rng.below(2_000) as usize;
        let numbers: Vec<u64> = (0..count).map(|_| rng.next()).collect();
        assert_eq!(hashids.encode(&numbers), Err(Error::TooLong));
        // Hex digits with a character that isn't one: the size is refused before the digits are read.
        assert_eq!(
            hashids.encode_hex(&rng.string(&b"0123456789abcdefABCDEF!".map(char::from), 12 * count)),
            Err(Error::TooLong)
        );
        assert_eq!(
            hashids.decode(&rng.string(&hostile_chars(), MAX_HASH_BYTES + 1)),
            Err(Error::TooLong)
        );
    }
}

fn hostile_chars() -> Vec<char> {
    DEFAULT_ALPHABET.chars().chain("á\t\0".chars()).collect()
}
