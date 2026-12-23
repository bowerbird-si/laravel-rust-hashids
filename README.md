# laravel-rust-hashids

<!-- kit:badges -->
[![CI](https://img.shields.io/github/actions/workflow/status/bowerbird-si/laravel-rust-hashids/ci.yml?branch=main&style=flat&logo=githubactions&logoColor=white&label=CI)](https://github.com/bowerbird-si/laravel-rust-hashids/actions/workflows/ci.yml) [![status: alpha](https://img.shields.io/badge/status-alpha-orange?style=flat)](#status-and-licence) [![crates.io](https://img.shields.io/crates/v/laravel-rust-hashids?style=flat&logo=rust&label=crates.io)](https://crates.io/crates/laravel-rust-hashids) [![docs.rs](https://img.shields.io/docsrs/laravel-rust-hashids?style=flat&logo=docsdotrs&label=docs.rs)](https://docs.rs/laravel-rust-hashids) [![PHP parity: full](https://img.shields.io/badge/parity-full%20%C2%B7%20332%20fixtures-brightgreen?style=flat&logo=php)](#php-parity) [![MSRV 1.99](https://img.shields.io/badge/MSRV-1.99-blue?style=flat&logo=rust)](#compatibility) [![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-brightgreen?style=flat&logo=rust)](https://github.com/bowerbird-si/laravel-rust-hashids/blob/main/crates/laravel-rust-hashids/src/lib.rs) [![Discord](https://img.shields.io/badge/community-Discord-5865F2?style=flat&logo=discord)](https://bowerbird.si/community)
<!-- /kit:badges -->

Rust port of [`vinkla/hashids`](https://github.com/vinkla/laravel-hashids): encode integers into short salted strings and decode them back, with named connections, a manager and facade functions for Laravel for Rust.
Use it to show `/invoices/q7Nj0mZnD0` instead of `/invoices/42`. Hashids is obfuscation, not encryption:
a few hashes are enough to recover the alphabet, so authorize every decoded id as you would any other
input. A hash check isn't authentication either: a hash made with another salt can pass it and decode
to another id, and a decode's running time varies with the salt. Changing a salt doesn't revoke old
links. There are two crates. `laravel-rust-hashids-core` is the algorithm of PHP's
[`hashids/hashids`](https://github.com/vinkla/hashids) 5.0.2, with no dependencies and no framework.
`laravel-rust-hashids` is the Laravel for Rust bridge on top of it, and re-exports all of the core crate.
Both give PHP's hashes, byte for byte, and are tested against fixtures that PHP itself generates.

**Status:** alpha: the first release.

## Quick start

Add the crates from crates.io:

```toml
[dependencies]
laravel-rust = "0.5"
laravel-rust-hashids = "0.4"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

`laravel-rust-hashids-core = "0.4"` is the algorithm alone, without Laravel or `laravel-rust`.

Register the provider, add a connection, and call the facade functions. A Laravel for Rust
application has `laravel-rust` and a runtime already; this program needs `tokio` for
`#[tokio::main]`:

```rust
//! Quick start: the README shows this program, and CI builds and runs it.

use std::process::ExitCode;

use laravel::Application;
use laravel_rust_hashids::{self as hashids, HashidsConfig, HashidsServiceProvider, Options};

#[tokio::main]
async fn main() -> ExitCode {
    // Register the provider and add a connection in your application builder.
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(HashidsServiceProvider::new());
        })
        .with_config(|config, _| {
            config
                .section_mut::<HashidsConfig>()
                .connection("invoices", Options::new().salt("my salt").min_length(10));
        })
        .create();

    // In a web application these calls run in a handler. `scope` stands in for one here.
    match app.scope(hashes).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn hashes() -> laravel::Result<()> {
    // The default connection, `main`.
    let hash = hashids::encode_one(42).await?;
    println!("42 is {hash}");

    // A hash from a URL is user input: one that fails the checks is a 404.
    match hashids::decode_one::<u64>(&hash).await {
        Ok(number) => println!("{hash} is {number} again"),
        Err(error) => println!("{hash}: {}", error.status()),
    }
    if let Err(error) = hashids::decode_one::<u64>("not a hash").await {
        println!("an invalid hash gives {}", error.status());
    }

    // A named connection.
    let invoices = hashids::connection("invoices").await?;
    let hash = invoices.encode_one(42)?;
    println!("with the `invoices` connection, 42 is {hash}");
    Ok(())
}
```

With no `HASHIDS_*` variables set, it prints:

```text
42 is 9x
9x is 42 again
an invalid hash gives 404 Not Found
with the `invoices` connection, 42 is q7Nj0mZnD0
```

The same program is [`crates/laravel-rust-hashids/examples/quickstart.rs`](crates/laravel-rust-hashids/examples/quickstart.rs);
CI builds and runs it. The [guide](docs/getting-started.md) shows the same calls in a route.

## PHP parity

<!-- kit:parity -->
Follows [vinkla/hashids](https://github.com/vinkla/laravel-hashids) 14.0.0 (commit `76b31ac86114`).

| Parity level | Abilities | Covered | Diverged | Planned | PHP fixtures | Last verified |
| --- | --- | --- | --- | --- | --- | --- |
| full | 83 | 38 | 45 | 0 | 332 | 2026-12-08 |

Fixtures are generated by PHP itself: PHP 8.4, graham-campbell/manager v5.3.0, hashids/hashids 5.0.2, laravel/framework v13.45.0, orchestra/testbench v11.3.1, vinkla/hashids 14.0.0.

Every ability is listed in [`parity.toml`](https://github.com/bowerbird-si/laravel-rust-hashids/blob/main/parity.toml), with the tests that cover it or the reason it differs.
<!-- /kit:parity -->

## Differences from PHP

Every deliberate difference is listed here, with its reason. Each one is a `diverged` row in
[`parity.toml`](parity.toml), with a test.

### The algorithm

These apply to both crates.

**Configuration**

- A salt with a line feed is rejected. PHP splits it wrongly and crashes on most of them.
- Text is UTF-8 by type. PHP guesses the encoding of bytes that aren't UTF-8 and replaces each bad
  byte with `?`.
- An alphabet needs 16 unique characters and can't contain a space, as in PHP. It also can't contain
  another whitespace or control character. PHP accepts one, and then can't decode a hash that ends
  with one of the six characters its `decode()` trims. An alphabet here has at most 256 unique
  characters, because decode shuffles the alphabet once per number.
- The minimum hash length is 0 to 1024. PHP has no limit, and a negative value pads nothing.
- `GUARD_DIV`, `SEP_DIV` and the GMP and BCMath classes aren't public. The arithmetic is native and
  needs no PHP extension.

**Encoding**

- A number is an integer up to `u64::MAX`. PHP also takes digit strings of any length (GMP reads a
  leading zero as an octal prefix), floats and booleans.
- A slice's indices are the positions. PHP uses the array's keys.
- No numbers, a negative number or a non-hex string is an error. PHP returns `''`.
- A hash is at most 4096 bytes, so at most 2048 numbers encode. PHP has no limit.

**Decoding**

- An empty or invalid hash is an error. PHP returns `[]`.
- Whitespace around a hash makes it invalid. PHP trims it first.
- A hash that passes the checks with a number above `u64::MAX`, up to `u128::MAX`, is out of range;
  above that it's invalid. PHP returns numbers of any size as decimal strings.
- `decode_hex` requires the marker digit and the chunk lengths `encode_hex` writes. PHP drops each
  number's first hex digit without looking, and throws a `TypeError` above `PHP_INT_MAX`.
- Nothing is cached between calls. PHP's shuffle cache keeps an entry per shuffled alphabet, and a
  decode adds one for each of its numbers: a hash of 100 numbers adds 100 entries.
- PHP's `multiByteSplit()` glues a line feed to the character before it. Here text is Unicode scalar
  values, which is also why a line feed in a salt is rejected.

### The Laravel bridge

These apply to `laravel-rust-hashids` only.

**Configuration**

- The default configuration has one connection, `main`. PHP's file also ships an `alternative`
  connection whose length is a placeholder string, so it throws a `TypeError` the first time it's used.
- A connection's length is an integer from 0 to 1024, and any other value stops the application at
  boot. PHP takes any integer, and keeps a numeric string until its first use throws: a length is
  configuration, so a mistake should stop the application.
- A connection is a salt, a length and an alphabet. There is no `driver` key, because it only selects
  an `extend()` resolver, which doesn't exist here.
- Nothing is merged at boot. The `HashidsConfig` section, with its defaults, is the configuration; PHP
  merges its `config/hashids.php` into the application's.
- Nothing is published with `vendor:publish`: there is no config file to copy. The configuration is the
  `HashidsConfig` section and four environment variables.

**Manager**

- `connection("")` is the default connection, as in PHP. `connection("0")` is the connection named
  `0`; PHP reads `'0'` as no name too, which makes a connection with that name unreachable.
- There is no `reconnect()` or `disconnect()`. The manager builds every connection when it's made and
  never changes, so there is nothing to rebuild or forget. New settings need a new manager.
- There is no `setDefaultConnection()`. The default is fixed when the manager is built, and
  `connection(name)` picks another one. Changing it at runtime would make each request depend on the
  requests before it.
- There is no `extend()`. Every connection is a `Hashids` built from its settings: a closure isn't
  configuration, and there is no second implementation to plug in.
- There is no `createConnection()` to override. `HashidsManager::new` builds each connection from
  its own settings, and an application can't substitute its own: connections are immutable values
  built once at startup, so there is nothing to override at runtime.
- `connection_names()` lists every configured connection. PHP's `getConnections()` lists the
  instances built so far, which is none before the first use; here every connection is built at boot.
- `HashidsConfig::connection_options(name)` returns a connection's settings by its literal name, or
  `None`. PHP's `getConnectionConfig()` reads the name with dot notation, so `main.salt` reaches inside
  a connection or throws. A connection name is a key, not a path.
- There is no `getFactory()`. `Options::build` is the factory, and it has no state to hand out.
- `Options::build` always returns a `Hashids`. PHP's factory builds `Hashids` itself, in a method a
  subclass can override, and is a singleton with a class alias. Here there is no factory object.
- PHP's `makeConnection()` asks the extensions, then the driver, then the factory, and `getConfig()`
  hands out the config repository. Here a connection is built from its settings, and the configuration
  is the `HashidsConfig` section.
- PHP's protected `getNamedConfig()` and `getConfigName()` have no equivalent. One section holds the
  connections and its type, `HashidsConfig`, is its key. `HashidsManager::new` checks that the default
  connection exists, and `connection()` reports a missing one.

**Service provider**

- The provider's `boot` builds every connection. A connection with invalid settings, or a default
  connection that isn't configured, stops the application before it serves a request. PHP throws on
  the first use of that connection instead.
- There is no `hashids.factory` binding. The provider registers the manager and the default
  connection; `Options::build` has no state, so it needs no registration.
- `Inject<Hashids>` is a singleton: a copy of the default connection as it was at boot, with the same
  settings and hashes. PHP's `hashids.connection` is a binding that asks the manager on every resolve,
  so it's the manager's own instance and follows a changed default.
- There is no `provides()`. PHP's provider lists its three bindings that way; neither provider is
  deferred.
- The application adds `HashidsServiceProvider` itself. Rust has no package discovery like Composer's
  `extra.laravel`.

**Facade**

- The facade functions encode, decode and pick a connection. PHP's facade also forwards the manager's
  own methods (`getDefaultConnection`, `setDefaultConnection`, `getConnections`, `reconnect`,
  `getFactory`); the ones that exist here are on the manager, which a handler takes with
  `Inject<HashidsManager>`.
- There is no global `Hashids` alias: Rust has none. `use laravel_rust_hashids as hashids;` gives
  `hashids::encode_one(1)`, the same shortcut.

## Installation and configuration

Add the crate as in the [quick start](#quick-start). Laravel for Rust has no package discovery, so
register the provider in your application builder:

```rust
use laravel::Application;
use laravel_rust_hashids::{HashidsConfig, HashidsServiceProvider, Options};

let builder = Application::configure()
    .with_providers(|providers| {
        providers.add(HashidsServiceProvider::new());
    })
    .with_config(|config, _| {
        config
            .section_mut::<HashidsConfig>()
            .connection("invoices", Options::new().salt("my salt").min_length(10));
    });
```

The provider registers two singletons: `HashidsManager`, every connection, and `Hashids`, the default
connection. A handler takes them with `Inject<HashidsManager>` and `Inject<Hashids>`.

The configuration is the `HashidsConfig` section, PHP's `config/hashids.php`. It has a `default`
connection name and `connections`, a map from a name to `Options`. Out of the box there is one
connection, `main`, with no salt, no minimum length and the default alphabet. Change the section in
`with_config`; those changes run after the environment is read, so they win over it.

The environment sets the default connection and the `main` connection:

| Variable | Default | Effect |
| --- | --- | --- |
| `HASHIDS_CONNECTION` | `main` | The default connection's name. It must name a configured connection. |
| `HASHIDS_SALT` | none | The salt of `main`. |
| `HASHIDS_LENGTH` | `0` | The minimum hash length of `main`, from 0 to 1024. |
| `HASHIDS_ALPHABET` | the default alphabet | The alphabet of `main`: 16 to 256 unique characters, no whitespace or control characters. |

Set a salt: without one, anyone can decode every id. The environment strips one matching pair of
quotes around a value, and reads `null`, `(null)`, `empty` and `(empty)`, in any letter case, as not
set. A salt that starts and ends with the same quote, or that is one of those words, belongs in the
configuration.

These stop the application at boot, before it serves a request:

- a variable that doesn't parse, such as `HASHIDS_LENGTH=ten`; the error names the variable;
- a connection with invalid settings: a salt with a line feed, a length above 1024, or an alphabet
  with fewer than 16 or more than 256 unique characters, or with whitespace or a control character;
- a default connection that isn't configured;
- a connection with an empty name.

The [guide](docs/index.md) covers routes, named connections and errors, and
[Migrating from PHP](docs/migrating-from-php.md) lists each PHP call with its Rust equivalent.

## Compatibility

<!-- kit:compatibility -->
| Crate | Framework | Lowest supported | Latest tested | MSRV |
| --- | --- | --- | --- | --- |
| `laravel-rust-hashids-core` | none | — | — | 1.99 |
| `laravel-rust-hashids` | `laravel-rust` 0.5 | 0.5.0 | 0.5.0 | 1.99 |
<!-- /kit:compatibility -->

<!-- kit:counts -->
80 tests · 332 PHP fixtures · 2 fuzz targets (counted by `kit readme`)
<!-- /kit:counts -->

<!-- kit:related -->
## Related packages

- [`laravel-go-hashids`](https://github.com/bowerbird-si/laravel-go-hashids): the Go version of this package.
<!-- /kit:related -->

## Contributing

Issues and pull requests are welcome, of any size: bug reports, failing test cases, docs fixes, new
features. Contributions written with AI coding agents are welcome too; please say what you checked. Run
`scripts/kit ci` before opening a pull request, and see [CONTRIBUTING.md](CONTRIBUTING.md). If you aren't
sure, open an issue first.

## Credits

Based on [vinkla/hashids](https://github.com/vinkla/laravel-hashids). Its licence notice is in [NOTICE](NOTICE).

## Status and licence

Maintenance status: active. MIT licensed, see [LICENSE](LICENSE).

Community package, not affiliated with Laravel.
