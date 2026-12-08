# Migrating from PHP

This page lists each call of vinkla/hashids 14.0.0 and hashids/hashids 5.0.2 with its Rust equivalent, then the calls that have none.

The hashes are PHP's, byte for byte: with the same salt, minimum length and alphabet, a hash made in
PHP decodes in Rust, and the other way round. The exceptions are listed under
[Differences from PHP](https://github.com/bowerbird-si/laravel-rust-hashids#differences-from-php).

## The facade and the container

`Hashids::` in PHP is `hashids::` in Rust, after `use laravel_rust_hashids as hashids;`. The facade
functions are `async`, so each call ends in `.await`.

| PHP | Rust |
| --- | --- |
| `Hashids::encode(1, 2, 3)` | `hashids::encode(&[1, 2, 3]).await?` |
| `Hashids::encode([1, 2, 3])` | `hashids::encode(&[1, 2, 3]).await?` |
| `Hashids::encode(1)` | `hashids::encode_one(1).await?` |
| `Hashids::decode($hash)` | `hashids::decode(&hash).await?` (a `404` when it fails) |
| `Hashids::decode($hash)[0]` | `hashids::decode_one::<i64>(&hash).await?` (a `404` when it fails) |
| `Hashids::encodeHex('deadbeef')` | `hashids::encode_hex("deadbeef").await?` |
| `Hashids::decodeHex($hash)` | `hashids::decode_hex(&hash).await?` (a `404` when it fails) |
| `Hashids::connection('invoices')->encode(1)` | `hashids::connection("invoices").await?.encode_one(1)?` |
| `Hashids::connection()` | `hashids::default_connection().await?` |
| `Hashids::getDefaultConnection()` | `manager.default_name()`, with `Inject<HashidsManager>` |
| `app('hashids')` | `Inject<HashidsManager>` in the handler |
| `app('hashids')->connection('invoices')` | `Inject<HashidsManager>` in the handler, then `manager.connection("invoices")?` |
| `app('hashids.connection')` | `Inject<Hashids>` in the handler |
| `$manager->getConnectionConfig('invoices')` | `laravel::config().section::<HashidsConfig>().connection_options("invoices")` |

Outside a handler, `laravel::resolve::<HashidsManager>().await?` gives the manager.

The facade's `decode`, `decode_one` and `decode_hex` turn every failed decode into `404 Not Found`,
where PHP returns `[]` or `''`. Without `HashidsServiceProvider` they are a `500`, like any call on
an application that lacks its configuration. Code that checked for an empty result no longer needs
to:

```php
$numbers = Hashids::decode($hash);
if ($numbers === []) {
    abort(404);
}
$id = $numbers[0];
```

```rust
let id: i64 = hashids::decode_one(&hash).await?;
```

A connection from `connection(name)` or `Inject<Hashids>` returns the core crate's typed `Error`
instead, and `?` makes it a `500`. Map a decode error to a `404` yourself:

```rust
let invoices = hashids::connection("invoices").await?;
let id: i64 = invoices.decode_one(&hash).map_err(|_| laravel::abort(404))?;
```

## Configuration

PHP's `config/hashids.php` is the `HashidsConfig` section. Change it in the application builder:

```php
// config/hashids.php
'default' => 'main',
'connections' => [
    'main' => [
        'salt' => '',
        'length' => 0,
        // 'alphabet' => 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890'
    ],
    'invoices' => ['salt' => 'my salt', 'length' => 10],
],
```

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

| PHP | Rust |
| --- | --- |
| `'default' => 'main'` | `HashidsConfig::default`, or `HASHIDS_CONNECTION` |
| `'connections' => [...]` | `HashidsConfig::connections`, a map from a name to `Options` |
| `'salt' => '...'` | `Options::salt`, or `HASHIDS_SALT` for `main` |
| `'length' => 10` | `Options::min_length`, or `HASHIDS_LENGTH` for `main` |
| `// 'alphabet' => '…'` | `Options::alphabet`, or `HASHIDS_ALPHABET` for `main`. PHP leaves the line commented out: the default alphabet. |
| `HashidsServiceProvider` in Composer's `extra.laravel` | `providers.add(HashidsServiceProvider::new())` |

PHP's package reads no environment variables; its config file holds the values. In Rust,
`HASHIDS_CONNECTION`, `HASHIDS_SALT`, `HASHIDS_LENGTH` and `HASHIDS_ALPHABET` set the default
connection and `main`, and `with_config` wins over them. To keep the salt of a PHP application, put
its `main` salt in `HASHIDS_SALT`, or the whole connection in `with_config`.

PHP's shipped `alternative` connection isn't there: its length is a placeholder that throws on first
use. A connection with invalid settings stops the application at boot, where PHP throws on the
connection's first use.

## The Hashids class

`Hashids\Hashids` of hashids/hashids is `Hashids` here, in `laravel_rust_hashids` and in
`laravel_rust_hashids_core`. It needs no application.

| PHP | Rust |
| --- | --- |
| `new Hashids()` | `Hashids::default()` |
| `new Hashids($salt)` | `Hashids::new(salt)?` |
| `new Hashids($salt, $length, $alphabet)` | `Options::new().salt(salt).min_length(length).alphabet(alphabet).build()?` |
| `$hashids->encode(1, 2, 3)` | `hashids.encode(&[1, 2, 3])?` |
| `$hashids->encode(1)` | `hashids.encode_one(1)?` |
| `$hashids->decode($hash)` | `hashids.decode(&hash)?`, a `Vec<u64>` |
| `$hashids->decode($hash)[0]` | `hashids.decode_one::<i64>(&hash)?` |
| `$hashids->encodeHex($hex)` | `hashids.encode_hex(hex)?` |
| `$hashids->decodeHex($hash)` | `hashids.decode_hex(&hash)?` |
| `HashidsFactory::make($config)` | `Options::build` |

With no salt, the results are PHP's own. `build` gives a `ConfigError` for settings it rejects; the
calls on a `Hashids` give an `Error`:

```rust
use laravel_rust_hashids::{ConfigError, Error, Hashids, Options};

fn php_vectors() -> Result<(), Error> {
    let hashids = Hashids::default();
    assert_eq!(hashids.encode(&[1, 2, 3])?, "o2fXhV");
    assert_eq!(hashids.encode_one(1)?, "jR");
    assert_eq!(hashids.decode("jR")?, [1]);
    assert_eq!(hashids.encode_hex("deadbeef")?, "wpVL4j9g");
    assert_eq!(hashids.decode_hex("wpVL4j9g")?, "deadbeef");
    Ok(())
}

fn salted() -> Result<(), ConfigError> {
    let salted = Options::new().salt("my salt").min_length(10).build()?;
    assert_eq!(salted.min_length(), 10);
    assert_eq!(salted.encode_one(42), Ok(String::from("q7Nj0mZnD0")));
    Ok(())
}
```

Where PHP returns `''` or `[]`, Rust returns an error:

| `Error` | When | PHP |
| --- | --- | --- |
| `Empty` | no numbers, an empty hex string or an empty hash | `''` or `[]` |
| `Negative` | a negative number | `''` |
| `NotHex` | a character outside `0-9a-fA-F` in `encode_hex` | `''` |
| `TooLong` | a hash longer than 4096 bytes | no limit |
| `InvalidHash` | a hash this configuration doesn't produce, or whitespace around it | `[]`, after trimming |
| `OutOfRange` | a number above the requested type, `u64::MAX` for `decode` | a decimal string |
| `CountMismatch` | `decode_one` got several numbers; an empty hash is `Empty` | an array of another length |

Settings PHP accepts and Rust rejects are a `ConfigError`: a salt with a line feed, a minimum length
above 1024, or an alphabet with whitespace, a control character, or more than 256 unique characters.
The README's [Differences from PHP](https://github.com/bowerbird-si/laravel-rust-hashids#differences-from-php)
gives the reason for each.

A number is an integer type from 8 to 64 bits. PHP also takes digit strings, floats and booleans;
convert those before you encode.

## Calls with no equivalent

| PHP | Instead |
| --- | --- |
| `Hashids::reconnect()`, `Hashids::disconnect()` | Nothing. Every connection is built once, at boot, and never changes. |
| `Hashids::extend($name, $closure)` | Nothing. Every connection is a `Hashids` built from its settings. |
| A `driver` key in a connection | Nothing: it selects an `extend()` resolver. |
| A `HashidsManager` subclass that overrides `createConnection()` | Nothing. `HashidsManager::new` builds every connection from its settings, once. |
| `Hashids::setDefaultConnection($name)` | `hashids::connection(name)` for that call, or `HASHIDS_CONNECTION` for the application. |
| `Hashids::getConnections()` | `manager.connection_names()`: every configured connection, not only the ones built so far. |
| `Hashids::getFactory()`, `app('hashids.factory')` | `Options::build`. |
| The `Hashids` root alias | `use laravel_rust_hashids as hashids;` |
| `php artisan vendor:publish` | Nothing to publish. Change the `HashidsConfig` section in `with_config`. |

Back to the [overview](index.md).
