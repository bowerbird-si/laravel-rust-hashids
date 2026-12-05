# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

### Added

- The package scaffold.
- The PHP parity oracle: 328 cases run through vinkla/hashids 14.0.0 and hashids/hashids 5.0.2, in the
  pinned PHP image, with a coverage matrix of 82 abilities.
- `laravel-rust-hashids-core`: the Hashids algorithm of PHP's `hashids/hashids` 5.0.2, matching its
  output byte for byte, with typed errors and limits where PHP fails silently or without bound.
