# laravel-rust-hashids

Rust port of vinkla/hashids: encode integers into short salted strings and decode them back, for Laravel for Rust.

Use it to show `/invoices/q7Nj0mZnD0` instead of `/invoices/42`. The hashes are those of PHP's
[`hashids/hashids`](https://github.com/vinkla/hashids) 5.0.2, byte for byte, so hashes made by a PHP
application decode here.

Hashids is obfuscation, not encryption. A few hashes are enough to recover the alphabet, and a hash
check isn't authentication: a hash made with another salt can pass it and decode to another id. Authorize
every decoded id as you would any other input.

There are two crates:

- `laravel-rust-hashids-core`: the algorithm, with no dependencies and no framework.
- `laravel-rust-hashids`: the Laravel for Rust bridge on top of it, a port of
  [`vinkla/hashids`](https://github.com/vinkla/laravel-hashids) 14.0.0. It has named connections, a
  manager, a service provider and facade functions, and re-exports all of the core crate.

| If you want to… | Read |
| --- | --- |
| Install the package, configure it and decode a hash from a route | [Getting started](getting-started.md) |
| Find the Rust equivalent of a PHP call | [Migrating from PHP](migrating-from-php.md) |

Every deliberate difference from PHP is listed, with its reason, in the
[README](https://github.com/bowerbird-si/laravel-rust-hashids#differences-from-php).

Community package, not affiliated with Laravel.
