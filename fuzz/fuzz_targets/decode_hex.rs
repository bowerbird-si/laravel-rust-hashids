#![no_main]

use std::sync::LazyLock;

use laravel_rust_hashids_core::Hashids;
use libfuzzer_sys::fuzz_target;

static HASHIDS: LazyLock<Hashids> = LazyLock::new(Hashids::default);

fuzz_target!(|input: &str| {
    if let Ok(hex) = HASHIDS.decode_hex(input) {
        assert!(hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')));
        assert_eq!(HASHIDS.encode_hex(&hex).as_deref(), Ok(input));
    }
});
