//! The adapter's public API against PHP's results: what `tests/conformance.rs` can't reach, and every
//! deliberate difference from PHP in the bridge, each named for its row in `parity.toml`.

use std::collections::BTreeMap;

use laravel::config::Env;

use crate::{ConfigError, HashidsConfig, HashidsManager, ManagerError, Options};

fn env(vars: &[(&str, &str)]) -> Env {
    vars.iter()
        .map(|(key, value)| (String::from(*key), String::from(*value)))
        .collect()
}

fn connections(config: &HashidsConfig) -> BTreeMap<String, Options> {
    config
        .connection_names()
        .map(|name| (name.to_owned(), config.connection_options(name).cloned()))
        .filter_map(|(name, options)| options.map(|options| (name, options)))
        .collect()
}

// --------------------------------------------------------------------------------------------- config

/// `laravel-hashids.config.default`, `laravel-hashids.config.connections` and
/// `laravel-hashids.config.connections.alternative`: the shipped config has one connection. PHP also
/// ships an `alternative` whose example values throw `TypeError` on first use.
#[test]
fn the_shipped_config_has_one_connection() {
    let config = HashidsConfig::default();
    assert_eq!(config.default, "main");
    assert_eq!(
        connections(&config),
        BTreeMap::from([("main".to_owned(), Options::default())])
    );
    assert_eq!(config.connection_names().collect::<Vec<_>>(), ["main"]);
}

/// `laravel-hashids.config.connection.salt`, `laravel-hashids.config.connection.length` and
/// `laravel-hashids.config.connection.alphabet`, as the environment sets them.
#[test]
fn the_environment_configures_the_default_and_main() {
    let config = HashidsConfig::from_env(&env(&[
        ("HASHIDS_CONNECTION", "main"),
        ("HASHIDS_SALT", "my salt"),
        ("HASHIDS_LENGTH", "8"),
        ("HASHIDS_ALPHABET", "0123456789abcdef"),
    ]));
    assert_eq!(config.default, "main");
    assert_eq!(
        config.connection_options("main"),
        Some(
            &Options::new()
                .salt("my salt")
                .min_length(8)
                .alphabet("0123456789abcdef")
        )
    );
}

#[test]
fn an_empty_variable_leaves_its_default() {
    let config = HashidsConfig::from_env(&env(&[("HASHIDS_SALT", ""), ("HASHIDS_LENGTH", "(empty)")]));
    assert_eq!(config, HashidsConfig::default());
}

#[test]
fn a_variable_that_doesnt_parse_is_reported_by_name() {
    let variables = env(&[("HASHIDS_LENGTH", "many")]);
    let config = HashidsConfig::from_env(&variables);
    assert_eq!(config, HashidsConfig::default());
    let error = variables.validate().unwrap_err();
    assert!(error.to_string().contains("`HASHIDS_LENGTH`"), "{error}");
}

/// `laravel-hashids.config.connections`: an application adds a connection, or replaces one.
#[test]
fn a_connection_is_added_or_replaced() {
    let mut config = HashidsConfig::default();
    config.connection("invoices", Options::new().salt("first"));
    config.connection("invoices", Options::new().salt("second").min_length(10));
    assert_eq!(
        config.connection_names().collect::<Vec<_>>(),
        ["invoices", "main"]
    );
    assert_eq!(
        config.connection_options("invoices"),
        Some(&Options::new().salt("second").min_length(10))
    );
}

/// `laravel-hashids.config.connection.salt`, `.length` and `.alphabet`: the defaults are PHP's.
#[test]
fn options_default_to_phps_values() {
    let options = Options::default();
    assert_eq!(options.salt, "");
    assert_eq!(options.min_length, 0);
    assert_eq!(options.alphabet, crate::DEFAULT_ALPHABET);
}

/// `laravel-hashids.manager.connection-config`: a connection's settings are read by its literal name.
/// PHP reads the name with dot notation, so `main.salt` reaches a nested value or crashes.
#[test]
fn a_connections_settings_are_read_by_its_literal_name() {
    let mut config = HashidsConfig::default();
    config.connection("a.b", Options::new().salt("dotted"));
    assert_eq!(
        config.connection_options("a.b"),
        Some(&Options::new().salt("dotted"))
    );
    assert_eq!(config.connection_options("a"), None);
    assert_eq!(config.connection_options("main.salt"), None);
}

/// `laravel-hashids.config.connection.length`: the length is an integer from 0 to 1024. PHP also
/// takes a negative one, which pads nothing, and has no upper bound.
#[test]
fn the_length_is_bounded_and_never_negative() {
    assert_eq!(Options::new().min_length(1024).build().map(|_| ()), Ok(()));
    assert!(matches!(
        Options::new().min_length(1025).build(),
        Err(ConfigError::MinLengthTooLarge { min_length: 1025, .. })
    ));
}

// -------------------------------------------------------------------------------------------- manager

/// `laravel-hashids.manager.construct`: every connection is built once. The hash is PHP's, from
/// `conformance/fixtures/cases/config.json#app-extra-connection`.
#[test]
fn the_manager_builds_every_connection_and_checks_the_default() {
    let mut config = HashidsConfig::default();
    config.connection("alerts", Options::new().salt("alerts").min_length(8));
    let manager = HashidsManager::new(&config).expect("every connection is valid");
    assert_eq!(manager.default_name(), "main");
    assert_eq!(manager.connection_names().collect::<Vec<_>>(), ["alerts", "main"]);
    assert_eq!(
        manager.connection("alerts").unwrap().encode_one(1).unwrap(),
        "yBdxV2J7"
    );
}

#[test]
fn a_missing_default_stops_the_manager() {
    let config = HashidsConfig {
        default: String::from("alerts"),
        ..HashidsConfig::default()
    };
    assert_eq!(
        HashidsManager::new(&config).err(),
        Some(ManagerError::NotConfigured {
            name: String::from("alerts")
        })
    );
}

/// PHP throws `InvalidArgumentException` on the first use of a bad connection. Here it stops the
/// application at boot, naming the connection.
#[test]
fn an_invalid_connection_stops_the_manager_with_its_name() {
    let mut config = HashidsConfig::default();
    config.connection("bad", Options::new().alphabet("abc"));
    match HashidsManager::new(&config) {
        Err(ManagerError::InvalidConnection { name, source }) => {
            assert_eq!(name, "bad");
            assert!(
                matches!(source, ConfigError::AlphabetTooShort { unique: 3, .. }),
                "{source}"
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_empty_connection_name_is_rejected() {
    let mut config = HashidsConfig::default();
    config.connection("", Options::default());
    assert_eq!(HashidsManager::new(&config).err(), Some(ManagerError::EmptyName));
}

/// `laravel-hashids.manager.connection` and `laravel-hashids.manager.connection.falsy-name`: an
/// empty name is the default connection, as in PHP. `'0'` is a connection's name, where PHP's falsy
/// check reads it as the default.
#[test]
fn an_empty_name_is_the_default_and_zero_is_a_name() {
    let manager = HashidsManager::new(&HashidsConfig::default()).unwrap();
    let default = manager.default_connection() as *const _;
    assert_eq!(
        manager.connection("").map(|hashids| hashids as *const _),
        Ok(default)
    );
    assert_eq!(
        manager.connection("0").map(|_| ()),
        Err(ManagerError::NotConfigured {
            name: String::from("0")
        })
    );

    let mut config = HashidsConfig::default();
    config.connection("0", Options::new().salt("zero"));
    let manager = HashidsManager::new(&config).unwrap();
    let expected = Options::new()
        .salt("zero")
        .build()
        .unwrap()
        .encode_one(1)
        .unwrap();
    assert_eq!(manager.connection("0").unwrap().encode_one(1), Ok(expected));
}

/// `laravel-hashids.manager.connection`: one name is one connection.
#[test]
fn a_name_always_gives_the_same_connection() {
    let manager = HashidsManager::new(&HashidsConfig::default()).unwrap();
    let first = manager.connection("main").unwrap() as *const _;
    assert_eq!(
        manager.connection("main").map(|hashids| hashids as *const _),
        Ok(first)
    );
}

/// `laravel-hashids.manager.default-get` and `laravel-hashids.manager.call`. The hashes are PHP's.
#[test]
fn the_manager_forwards_to_the_default_connection() {
    let manager = HashidsManager::new(&HashidsConfig::default()).unwrap();
    assert_eq!(manager.default_name(), "main");
    assert_eq!(manager.encode(&[1, 2, 3]).unwrap(), "o2fXhV");
    assert_eq!(manager.encode_one(1).unwrap(), "jR");
    assert_eq!(manager.decode("o2fXhV").unwrap(), [1, 2, 3]);
    assert_eq!(manager.decode_one::<i64>("jR").unwrap(), 1);
    assert_eq!(manager.encode_hex("deadbeef").unwrap(), "wpVL4j9g");
    assert_eq!(manager.decode_hex("wpVL4j9g").unwrap(), "deadbeef");
}

/// `laravel-hashids.manager.reconnect`, `laravel-hashids.manager.disconnect` and
/// `laravel-hashids.manager.default-set`: the manager is immutable. Changed settings give a new
/// manager, and the old one keeps its connections.
#[test]
fn changed_settings_give_a_new_manager() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<HashidsManager>();

    let first = HashidsManager::new(&HashidsConfig::default()).unwrap();
    let mut config = HashidsConfig {
        default: String::from("other"),
        ..HashidsConfig::default()
    };
    config.connection("other", Options::new().salt("other-salt"));
    let second = HashidsManager::new(&config).unwrap();
    assert_eq!(first.default_name(), "main");
    assert_eq!(second.default_name(), "other");
    assert_eq!(first.encode_one(1).unwrap(), "jR");
    assert_eq!(second.encode_one(1).unwrap(), "LR");
    assert_eq!(
        first.connection("other").map(|_| ()),
        Err(ManagerError::NotConfigured {
            name: String::from("other")
        })
    );
}

/// `laravel-hashids.manager.connections`: every configured connection, not the ones built so far.
#[test]
fn every_configured_connection_is_listed() {
    let mut config = HashidsConfig::default();
    config.connection("alerts", Options::new().salt("alerts"));
    let manager = HashidsManager::new(&config).unwrap();
    assert_eq!(manager.connection_names().collect::<Vec<_>>(), ["alerts", "main"]);
}

#[test]
fn debug_hides_salts() {
    let mut config = HashidsConfig::default();
    config.connection("secret-name", Options::new().salt("secret-salt"));
    let manager = HashidsManager::new(&config).unwrap();
    assert!(!format!("{manager:?}").contains("secret-salt"), "{manager:?}");
    assert!(!format!("{config:?}").contains("secret-salt"), "{config:?}");
}

#[test]
fn errors_read_well() {
    let missing = ManagerError::NotConfigured {
        name: String::from("nope"),
    };
    assert_eq!(missing.to_string(), "hashids connection `nope` isn't configured");
    assert!(std::error::Error::source(&missing).is_none());

    let mut config = HashidsConfig::default();
    config.connection("bad", Options::new().alphabet("abc"));
    let Err(invalid) = HashidsManager::new(&config) else {
        panic!("the connection is invalid");
    };
    assert_eq!(
        invalid.to_string(),
        "hashids connection `bad` is invalid: the alphabet has 3 unique characters; at least 16 are needed"
    );
    assert!(std::error::Error::source(&invalid).is_some());
    assert_eq!(
        ManagerError::EmptyName.to_string(),
        "a hashids connection has an empty name"
    );
}
