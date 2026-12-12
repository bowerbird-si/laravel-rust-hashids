#![no_main]

use std::sync::LazyLock;

use laravel_rust_hashids_core::Hashids;
use libfuzzer_sys::fuzz_target;

static HASHIDS: LazyLock<Hashids> = LazyLock::new(Hashids::default);

fuzz_target!(|input: &str| {
    if let Ok(numbers) = HASHIDS.decode(input) {
        assert_eq!(HASHIDS.encode(&numbers).as_deref(), Ok(input));
    }
});
