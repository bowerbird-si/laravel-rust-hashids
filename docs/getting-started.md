# Getting started

This page adds laravel-rust-hashids to a Laravel for Rust application and turns the ids in its URLs into short hashes.

## Install

Add the crate from crates.io:

```toml
[dependencies]
laravel-rust-hashids = "0.2"
```

For the algorithm alone, without Laravel, `laravel-rust-hashids-core = "0.2"` is on crates.io too.

It needs `laravel-rust` 0.3 and Rust 1.99 or newer. It re-exports everything of
`laravel-rust-hashids-core`, the algorithm, so one dependency is enough.

## Register the provider

Laravel for Rust has no package discovery, so the application adds the provider itself:

```rust
use laravel::Application;
use laravel_rust_hashids::HashidsServiceProvider;

let builder = Application::configure()
    .with_providers(|providers| {
        providers.add(HashidsServiceProvider::new());
    });
```

That gives one connection, `main`, set from the environment.

## The environment

| Variable | Default | Effect |
| --- | --- | --- |
| `HASHIDS_CONNECTION` | `main` | The default connection's name. It must name a configured connection. |
| `HASHIDS_SALT` | none | The salt of `main`. |
| `HASHIDS_LENGTH` | `0` | The minimum hash length of `main`, from 0 to 1024. |
| `HASHIDS_ALPHABET` | the default alphabet | The alphabet of `main`: 16 to 256 unique characters, no whitespace or control characters. |

Set a salt. Without one, the hashes are the same as everyone else's and anyone can decode them:

```sh
HASHIDS_SALT="a long random string"
HASHIDS_LENGTH=8
```

The environment strips one matching pair of quotes around a value, and reads `null`, `(null)`,
`empty` and `(empty)`, in any letter case, as not set. A salt that starts and ends with the same
quote, or that is one of those words, belongs in the configuration ([below](#a-named-connection)).

A variable set to bytes that aren't valid UTF-8 stops the application when it boots. A salt that
can't be read must not fall back to none; the error names the variable, not its value.

Hashids is obfuscation, not encryption. A few hashes are enough to recover the alphabet, and a hash
made with another salt can pass the checks and decode to another number instead of failing: PHP behaves
the same. Hashids gives no integrity or authenticity, so authorize a decoded id as you would any other
input. A decode's running time varies with the salt too, and changing a salt doesn't revoke old links.

## A first route

A hash is a route parameter. Take it with `Params`, decode it, and use the number:

```rust
use std::process::ExitCode;

use laravel::prelude::*;
use laravel_rust_hashids::{self as hashids, HashidsServiceProvider};

async fn show(Params(user): Params<String>) -> laravel::Result<String> {
    let id: i64 = hashids::decode_one(&user).await?;
    // Look the user up with `id`, and check that the visitor may see it.
    Ok(format!("User {id}"))
}

fn web(route: &mut Router) {
    route.get("/users/{user}", show);
}

fn main() -> ExitCode {
    Application::configure()
        .with_providers(|providers| {
            providers.add(HashidsServiceProvider::new());
        })
        .with_routing(|routing, _| {
            routing.web(web);
        })
        .run()
}
```

With no salt, `GET /users/jR` answers `User 1`, and `GET /users/not-a-hash` is a `404 Not Found`.
The argument must be `Params<String>`: a bare `String` argument reads the request body, not the
parameter.

To build a link, encode the id:

```rust
let url = format!("/users/{}", hashids::encode_one(id).await?);
```

The default alphabet is safe in a URL. A custom alphabet should keep to letters, digits, `-` and `_`:
a `/`, `?`, `#` or `%` in it ends up in a hash, where it changes the URL.

The `hashids::` functions are the facade, PHP's `Hashids::`. They are `async`, and they need the
application's scope: a handler, a command, a queued job, or `Application::scope`. Without
`HashidsServiceProvider` each is a `500`, and outside the application they panic.

| Function | PHP | With no salt |
| --- | --- | --- |
| `encode(&[1, 2, 3])` | `Hashids::encode(1, 2, 3)` | `"o2fXhV"` |
| `encode_one(1)` | `Hashids::encode(1)` | `"jR"` |
| `decode("o2fXhV")` | `Hashids::decode('o2fXhV')` | `[1, 2, 3]` |
| `decode_one::<i64>("jR")` | `Hashids::decode('jR')[0]` | `1` |
| `encode_hex("deadbeef")` | `Hashids::encodeHex('deadbeef')` | `"wpVL4j9g"` |
| `decode_hex("wpVL4j9g")` | `Hashids::decodeHex('wpVL4j9g')` | `"deadbeef"` |
| `connection("invoices")` | `Hashids::connection('invoices')` | the `invoices` connection |
| `default_connection()` | `Hashids::connection()` | the default connection |

A number is any integer type from 8 to 64 bits, up to `u64::MAX`. Models' `i64` ids work without a
cast.

## A named connection

Add connections to the `HashidsConfig` section in `with_config`. Each one is an `Options`: a salt, a
minimum length and an alphabet.

```rust
use laravel::Application;
use laravel_rust_hashids::{HashidsConfig, HashidsServiceProvider, Options};

let builder = Application::configure()
    .with_providers(|providers| {
        providers.add(HashidsServiceProvider::new());
    })
    .with_config(|config, env| {
        let mut invoices = Options::new().min_length(10);
        if let Some(salt) = env.get::<String>("INVOICES_SALT") {
            invoices.salt = salt;
        }
        config.section_mut::<HashidsConfig>().connection("invoices", invoices);
    });
```

`with_config` runs after the environment is read, so what it sets wins over the `HASHIDS_*` variables.
`connection` adds a connection or replaces the one with that name, `main` included. To make another
connection the default, set `config.section_mut::<HashidsConfig>().default`, or `HASHIDS_CONNECTION`.

Use it with the facade:

```rust
let invoices = hashids::connection("invoices").await?;
let hash = invoices.encode_one(42)?;
```

With the salt `my salt` and the minimum length 10, 42 is `q7Nj0mZnD0`.

## Inject the services

The provider registers two singletons. A handler takes them as arguments:

- `Inject<Hashids>`: the default connection, PHP's `app('hashids.connection')`.
- `Inject<HashidsManager>`: every connection, PHP's `app('hashids')`.

```rust
use laravel::container::Inject;
use laravel::routing::Params;
use laravel_rust_hashids::{Hashids, HashidsManager};

async fn invoice(
    Params(hash): Params<String>,
    hashids: Inject<Hashids>,
    manager: Inject<HashidsManager>,
) -> laravel::Result<String> {
    let number = hashids.decode_one::<i64>(&hash).map_err(|_| laravel::abort(404))?;
    Ok(manager.connection("invoices")?.encode_one(number)?)
}
```

The manager has `connection(name)` (`""` is the default connection), `default_connection()`,
`default_name()`, `connection_names()`, and `encode`, `encode_one`, `decode`, `decode_one`,
`encode_hex` and `decode_hex` on the default connection.

Code with no handler argument resolves the manager instead:

```rust
let manager = laravel::resolve::<HashidsManager>().await?;
```

## Errors

The facade functions return `laravel::Result`, so `?` turns an error into a response:

| Call | Fails when | Response |
| --- | --- | --- |
| `decode`, `decode_one`, `decode_hex` | the hash isn't one the connection produces: it's empty, too long, has whitespace around it, holds several numbers for `decode_one`, or a number out of range | `404 Not Found`, with no message |
| `encode`, `encode_one`, `encode_hex` | there are no numbers, a number is negative, the hex isn't hex, or the hash would be longer than 4096 bytes | `500` |
| `connection(name)` | no connection has that name | `500` |

A hash in a URL is user input, so one that fails the checks is a missing page. A number that can't be
encoded is a bug. The `404` isn't a tamper check: the checks accept any hash the connection produces,
so a hash from another salt or connection passes them and gives another id, and so does a hash
edited into another valid one.

`Inject<Hashids>` and the manager return the typed errors of the core crate instead: `Error` (`Empty`,
`Negative`, `NotHex`, `TooLong`, `InvalidHash`, `OutOfRange`, `CountMismatch`) and `ManagerError`
(`NotConfigured`, `InvalidConnection`, `EmptyName`). With `?` they become a `500`. Map a decode error
to a `404` yourself, as the `invoice` handler above does with `laravel::abort(404)`.

## What stops the application at boot

The provider's `boot` builds every connection. These stop the application before it serves a request:

- a `HASHIDS_*` variable that doesn't parse, such as `HASHIDS_LENGTH=ten`; the error names it;
- a connection with invalid settings: a salt with a line feed, a minimum length above 1024, or an
  alphabet with fewer than 16 or more than 256 unique characters, a space, other whitespace or a
  control character;
- a default connection that isn't configured, such as `HASHIDS_CONNECTION=invoices` with no
  `invoices` connection;
- a connection with an empty name.

The error names the connection, for example ``hashids connection `main` is invalid``. PHP throws on
the first use of that connection instead.

Next: [Migrating from PHP](migrating-from-php.md) lists each PHP call with its Rust equivalent.
