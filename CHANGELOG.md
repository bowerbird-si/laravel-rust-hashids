# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

## [0.5.0] - 2026-12-27

Requires `laravel-rust` 0.7 (was 0.5).

### Changed

- **Breaking:** requires `laravel-rust` 0.7 (was 0.5).

### Migration from 0.4
Update both dependencies if you use the Laravel adapter.
Before:

```toml
[dependencies]
laravel-rust = "0.5"
laravel-rust-hashids = "0.4"
```

After:

```toml
[dependencies]
laravel-rust = "0.7"
laravel-rust-hashids = "0.5"
```

If you use only `laravel-rust-hashids-core`, update it to `"0.5"`. The core crate remains independent of Laravel.

## [0.4.0] - 2026-12-23

Requires `laravel-rust` 0.5 (was 0.4).

### Changed

- **Breaking:** requires `laravel-rust` 0.5 (was 0.4).

### Added

- A Discord community badge, a "Questions and help" contact in the issue chooser and `SUPPORT.md`.

### Fixed

- The install commands and requirement lines in the README and the guides name the current versions.

### Migration from 0.3

Update both dependencies if you use the Laravel adapter.

Before:

```toml
[dependencies]
laravel-rust = "0.4"
laravel-rust-hashids = "0.3"
```

After:

```toml
[dependencies]
laravel-rust = "0.5"
laravel-rust-hashids = "0.4"
```

If you use only `laravel-rust-hashids-core`, update it to `"0.4"`. The core crate remains independent of Laravel.

## [0.3.0] - 2026-12-17

Requires `laravel-rust` 0.4 (was 0.3).

### Changed

- **Breaking:** requires `laravel-rust` 0.4 (was 0.3).

### Migration from 0.2

Update both dependencies if you use the Laravel adapter.

Before:

```toml
[dependencies]
laravel-rust = "0.3"
laravel-rust-hashids = "0.2"
```

After:

```toml
[dependencies]
laravel-rust = "0.4"
laravel-rust-hashids = "0.3"
```

If you use only `laravel-rust-hashids-core`, update it to `"0.3"`. The core crate remains independent of Laravel.

## [0.2.1] - 2026-12-12

### Fixed

- Cap the collected alphabet buffer at 256 unique characters while preserving the `0.2.x`
  `ConfigError::AlphabetSpace` precedence and exact `ConfigError::AlphabetTooLong.unique` count.

### Added

- Check the provider's shipped config against the PHP fixtures and fuzz both decoders.

## [0.2.0] - 2026-12-11

Requires `laravel-rust` 0.3 (was 0.2).

### Changed

- **Breaking:** requires `laravel-rust` 0.3 (was 0.2).

### Migration from 0.1

Update both dependencies in `Cargo.toml`, keeping any existing feature flags.

Before:

```toml
[dependencies]
laravel-rust = "0.2"
laravel-rust-hashids = "0.1"
```

After:

```toml
[dependencies]
laravel-rust = "0.3"
laravel-rust-hashids = "0.2"
```

## [0.1.0] - 2026-12-08

First release, alpha.

### Added

- `laravel-rust-hashids-core`: the Hashids algorithm of PHP's `hashids/hashids` 5.0.2. Where both
  take the input, it gives PHP's output, apart from the differences listed below. It has typed
  errors, and limits where PHP fails silently or without bound: a hash is at most 4096 bytes, the
  minimum length is 0 to 1024, an alphabet has at most 256 unique characters and no whitespace or
  control character, and a salt has no line feed.
- `laravel-rust-hashids`: the Laravel for Rust bridge of `vinkla/hashids` 14.0.0, on the core crate:
  a `HashidsConfig` section, a `HashidsManager` with named connections, `HashidsServiceProvider`, and
  facade functions where a failed decode is a `404`. The application boots only once every connection
  is built.
- The environment variables `HASHIDS_CONNECTION`, `HASHIDS_SALT`, `HASHIDS_LENGTH` and
  `HASHIDS_ALPHABET`.
- Guides: getting started, and migrating from PHP.

### Differences from PHP

- Hashids is obfuscation, not encryption: a hash made with another salt can pass the checks and
  decode to other numbers. The README says so.
- 45 of the 83 abilities in the coverage matrix differ on purpose, each with its reason in
  `parity.toml` and the README. Among them: `encode` takes integers, where PHP also casts digit
  strings, floats and booleans; a hash with whitespace around it is invalid; numbers come back as
  `u64`, where PHP gives a decimal string above `PHP_INT_MAX`; and the manager is immutable, so there
  is no `reconnect`, `disconnect`, `extend` or `setDefaultConnection`.
