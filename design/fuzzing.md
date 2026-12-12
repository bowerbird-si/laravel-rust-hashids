# Fuzzing

The `decode` and `decode_hex` targets live in `fuzz/`. Both take UTF-8 strings and check
that every decoded value re-encodes to its input. `decode_hex` also checks that the result
contains only lowercase hex digits. The committed seeds cover valid hashes, invalid input and
the input size limit.

Build and run both targets on the release candidate with AddressSanitizer. Use a copy of the
seeds so libFuzzer can grow the corpus without changing the committed files.

```sh
WORK=$(mktemp -d)
cp -r fuzz/corpus "$WORK/corpus"
nice -n 10 cargo +nightly fuzz build
for target in decode decode_hex; do
    nice -n 10 cargo +nightly fuzz run "$target" -- "$WORK/corpus/$target" \
        -max_len=8192 -max_total_time=300 -print_final_stats=1
done
```

## v0.2.1 smoke run

On 2026-12-12, both targets ran on the release code at `a2fdc73` on Linux x86_64 with
rustc 1.102.0-nightly (5f4effd57), cargo-fuzz 0.13.2, AddressSanitizer, and
`-max_len=8192 -max_total_time=5`.

| Target | Executions | Edges | Result |
| --- | ---: | ---: | --- |
| `decode` | 82,473 | 322 | No crash |
| `decode_hex` | 104,466 | 365 | No crash |
