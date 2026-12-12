//! The bridge's conformance cases from `conformance/fixtures/cases` (`config`, `factory`, `manager`,
//! `provider`, `facade`), run through this crate with PHP's results as the oracle. A failure names its
//! case: `group/case-id`, step and operation.
//!
//! Every step is compared with PHP through the application's own section, the container and the
//! manager. A result that differs from PHP's is allowed only where [`DIVERGENCES`] lists it, with the
//! result this crate gives; each listed case has a `diverged` ability in `parity.toml`. A step nothing
//! can run must name the `diverged` ability that says why, or work with what such a step didn't return.
//! `src/tests.rs` and `tests/application.rs` show each replacement.
//!
//! A step works with what an earlier step returned only where its fixture says so (`{"$step": n}`).
//! `same` compares the instances this crate really has: a connection a manager keeps, and a copy of it
//! that the container or the facade gave, are not the same.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::Arc,
};

use laravel::Application;
use laravel_rust_hashids::{
    ConfigError, Hashids, HashidsConfig, HashidsManager, HashidsServiceProvider, ManagerError, Options,
};
use serde_json::{Map, Value, json};

/// This crate's connection type, as PHP's `Hashids\Hashids` has its place.
const HASHIDS: &str = "laravel_rust_hashids::Hashids";
/// This crate's manager type, as PHP's `Vinkla\Hashids\HashidsManager` has its place.
const MANAGER: &str = "laravel_rust_hashids::HashidsManager";

// --------------------------------------------------------------------------------------------- settings

/// A connection's settings as this crate holds them, or why it can't hold PHP's value.
type Settings = Result<Options, String>;

/// A copy of settings, to change one field of.
fn copy(options: &Options) -> Options {
    Options::new()
        .salt(options.salt.clone())
        .min_length(options.min_length)
        .alphabet(options.alphabet.clone())
}

/// Sets one field of a connection's settings, as PHP's factory reads it.
fn set_field(entry: &mut Settings, field: &str, value: &Value) {
    let Ok(options) = entry else {
        return;
    };
    let mut next = copy(options);
    *entry = match field {
        "salt" => match value.as_str() {
            Some(salt) => {
                next.salt = salt.to_owned();
                Ok(next)
            }
            None => Err(format!("the salt is {value}")),
        },
        "length" => match value.as_u64().and_then(|length| usize::try_from(length).ok()) {
            Some(length) => {
                next.min_length = length;
                Ok(next)
            }
            None => Err(format!("the length is {value}")),
        },
        "alphabet" => match value.as_str() {
            Some(alphabet) => {
                next.alphabet = alphabet.to_owned();
                Ok(next)
            }
            None => Err(format!("the alphabet is {value}")),
        },
        // PHP's factory ignores every other key, such as `driver` and the `name` the manager adds.
        _ => Ok(next),
    };
}

/// The settings of one connection, from the config array PHP's factory takes.
fn settings(value: &Value) -> Settings {
    if !value.is_object() && !value.is_array() {
        return Err(format!("the connection is {value}"));
    }
    let mut entry = Ok(Options::default());
    for field in ["salt", "length", "alphabet"] {
        if let Some(field_value) = value.get(field) {
            set_field(&mut entry, field, field_value);
        }
    }
    entry
}

/// Laravel's dot notation: an object up to two levels under `hashids` becomes dotted keys, so
/// `connections.main.salt` is one key whether the application wrote it as one or as an array.
fn flatten(prefix: &str, value: &Value, keys: &mut Vec<(String, Value)>) {
    let depth = prefix.matches('.').count();
    match value {
        Value::Object(fields) if depth < 3 && !fields.is_empty() => {
            for (key, field) in fields {
                flatten(&format!("{prefix}.{key}"), field, keys);
            }
        }
        Value::Object(_) if depth < 3 => keys.push((prefix.to_owned(), Value::Object(Map::new()))),
        _ => keys.push((prefix.to_owned(), value.clone())),
    }
}

/// The `hashids` config of a case's application, as this crate expresses it.
#[derive(Debug, PartialEq)]
struct Section {
    default: Result<String, String>,
    connections: BTreeMap<String, Settings>,
}

impl Section {
    /// The keys an application set before the steps, as Laravel's config merge leaves them: a
    /// `connections` key the application set replaces the package's connections.
    fn from_app_config(app_config: Option<&Value>) -> Self {
        let mut app_config = app_config.cloned().unwrap_or(Value::Null);
        // A connection named with a dot, such as `a.b`, is one key: dot notation can't write it.
        let mut dotted = Vec::new();
        let connections = match app_config.get_mut("hashids.connections") {
            Some(connections) => Some(connections),
            None => app_config
                .get_mut("hashids")
                .and_then(|hashids| hashids.get_mut("connections")),
        };
        if let Some(connections) = connections.and_then(Value::as_object_mut) {
            let names = connections
                .keys()
                .filter(|name| name.contains('.'))
                .cloned()
                .collect::<Vec<_>>();
            for name in names {
                let connection = connections.remove(&name).expect("the connection");
                dotted.push((name, connection));
            }
        }
        let mut keys = Vec::new();
        flatten("", &app_config, &mut keys);
        let replaced =
            !dotted.is_empty() || keys.iter().any(|(key, _)| key.starts_with("hashids.connections"));
        let mut section = Self {
            default: Ok(String::from("main")),
            connections: if replaced {
                BTreeMap::new()
            } else {
                BTreeMap::from([(String::from("main"), Ok(Options::default()))])
            },
        };
        for (key, value) in keys {
            let key = key.trim_start_matches('.');
            let key = key.strip_prefix("hashids.").unwrap_or(key);
            if key == "default" {
                section.default = value
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("the default connection is {value}"));
            } else if let Some(rest) = key.strip_prefix("connections.") {
                let (name, field) = rest
                    .split_once('.')
                    .map_or((rest, None), |(name, field)| (name, Some(field)));
                let entry = section
                    .connections
                    .entry(name.to_owned())
                    .or_insert_with(|| Ok(Options::default()));
                match field {
                    Some(field) => set_field(entry, field, &value),
                    None if value.is_object() || value.is_array() => *entry = settings(&value),
                    None => *entry = Err(format!("the connection is {value}")),
                }
            }
        }
        for (name, connection) in dotted {
            section.connections.insert(name, settings(&connection));
        }
        section
    }

    /// The section as this crate's type holds it, or `None` when a value has no place in it.
    fn port_config(&self) -> Option<HashidsConfig> {
        let mut config = HashidsConfig::default();
        config.default = self.default.clone().ok()?;
        config.connections.clear();
        for (name, settings) in &self.connections {
            config.connections.insert(name.clone(), settings.clone().ok()?);
        }
        Some(config)
    }

    /// Why [`Self::port_config`] gives `None`.
    fn problem(&self) -> Option<String> {
        self.default.clone().err().or_else(|| {
            self.connections.iter().find_map(|(name, settings)| {
                settings
                    .as_ref()
                    .err()
                    .map(|why| format!("connection `{name}`: {why}"))
            })
        })
    }

    /// A connection's settings, where this crate holds them.
    fn options(&self, name: &str) -> Result<Options, String> {
        match self.connections.get(name) {
            Some(Ok(options)) => Ok(options.clone()),
            Some(Err(why)) => Err(format!(
                "connection `{name}`: {why} has no place in this crate's config"
            )),
            None => Err(format!("this crate configures no connection named `{name}`")),
        }
    }
}

// ---------------------------------------------------------------------------------------------- refusal

/// Why a step gave nothing, as this crate says it.
#[derive(Debug, Clone, PartialEq)]
enum Refusal {
    NotConfigured(String),
    Invalid(ConfigError),
    /// A value in PHP's config that this crate's types can't hold.
    Unrepresentable(String),
    /// A call on a connection failed.
    Core(String),
    /// A facade function returned an HTTP error.
    Facade(String),
}

impl From<ManagerError> for Refusal {
    fn from(error: ManagerError) -> Self {
        match error {
            ManagerError::NotConfigured { name, .. } => Self::NotConfigured(name),
            ManagerError::InvalidConnection { source, .. } => Self::Invalid(source),
            ManagerError::EmptyName => Self::Unrepresentable(String::from("a connection with an empty name")),
            _ => Self::Unrepresentable(String::from("a manager error this test doesn't know")),
        }
    }
}

impl Refusal {
    /// Whether PHP's exception is this rejection too. A `TypeError` is PHP rejecting a value that a
    /// typed config can't hold in the first place.
    fn agrees(&self, php: &Value) -> bool {
        let message = php["throws"]["message"].as_str().unwrap_or("");
        match self {
            Self::NotConfigured(name) => message.contains(&format!("Connection [{name}] not configured")),
            Self::Invalid(ConfigError::AlphabetTooShort { .. }) => message.contains("at least 16 unique"),
            Self::Invalid(ConfigError::AlphabetSpace) => message.contains("contain spaces"),
            Self::Invalid(ConfigError::SaltLineFeed) => php["throws"]["class"] == "ValueError",
            Self::Invalid(_) => false,
            Self::Unrepresentable(_) => php["throws"]["class"] == "TypeError",
            Self::Core(_) => php.get("throws").is_some(),
            Self::Facade(why) => why.contains("isn't configured") && message.contains("not configured"),
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured(name) => write!(f, "no connection is named `{name}`"),
            Self::Invalid(source) => write!(f, "the connection is invalid: {source}"),
            Self::Unrepresentable(why) => write!(f, "{why}"),
            Self::Core(why) => write!(f, "the call failed: {why}"),
            Self::Facade(why) => write!(f, "the facade returned an error: {why}"),
        }
    }
}

/// The application's manager, or why there is none.
#[derive(Debug, Clone)]
enum Built {
    /// The application's manager, as the container resolved it.
    Manager(Arc<HashidsManager>),
    /// The application didn't boot: what the manager's constructor refused, and what boot said.
    Refused { error: ManagerError, boot: String },
    /// A value in PHP's config has no place in this crate's, so there is no application.
    Unrepresentable(String),
}

impl Built {
    fn refusal(&self) -> Option<Refusal> {
        match self {
            Self::Manager(_) => None,
            Self::Refused { error, .. } => Some(Refusal::from(error.clone())),
            Self::Unrepresentable(why) => Some(Refusal::Unrepresentable(why.clone())),
        }
    }

    /// A connection the manager keeps: the instance itself.
    fn connection(&self, name: &str) -> Result<&Hashids, Refusal> {
        match self {
            Self::Manager(manager) => manager.connection(name).map_err(Refusal::from),
            other => Err(other.refusal().expect("a refusal")),
        }
    }

    fn default_name(&self) -> String {
        match self {
            Self::Manager(manager) => manager.default_name().to_owned(),
            _ => unreachable!("asked for the default name of a manager that wasn't built"),
        }
    }
}

impl std::fmt::Display for Built {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Manager(_) => f.write_str("the manager was built"),
            Self::Refused { boot, .. } => f.write_str(boot),
            Self::Unrepresentable(why) => write!(f, "{why}"),
        }
    }
}

// ----------------------------------------------------------------------------------------------- parity

fn parity_toml() -> toml::Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../parity.toml");
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    toml::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The abilities `parity.toml` marks `diverged`.
fn diverged_abilities() -> BTreeSet<String> {
    parity_toml()["ability"]
        .as_array()
        .expect("`[[ability]]` rows")
        .iter()
        .filter(|row| row["status"].as_str() == Some("diverged"))
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .collect()
}

/// The steps nothing can run, each with the `diverged` ability in `parity.toml` that says why.
fn documents(call: &str, args: &[Value], php: &Value) -> Option<&'static str> {
    match (call, args.first().and_then(Value::as_str)) {
        ("provider_resolve", Some("hashids.factory" | "Vinkla\\Hashids\\HashidsFactory")) => {
            Some("laravel-hashids.provider.factory")
        }
        ("manager_reconnect", _) => Some("laravel-hashids.manager.reconnect"),
        ("manager_disconnect", _) => Some("laravel-hashids.manager.disconnect"),
        ("manager_default_set", _) => Some("laravel-hashids.manager.default-set"),
        ("manager_extend", _) => Some("laravel-hashids.manager.extend"),
        ("manager_connections", _) => Some("laravel-hashids.manager.connections"),
        ("manager_factory", _) => Some("laravel-hashids.manager.factory"),
        ("manager_config_name", _) => Some("laravel-hashids.manager.config-name"),
        ("manager_named_config", _) => Some("laravel-hashids.manager.named-config"),
        ("provider_provides", _) => Some("laravel-hashids.provider.provides"),
        ("provider_publish_paths", _) => Some("laravel-hashids.config.publish"),
        ("provider_composer_extra", _) => Some("laravel-hashids.provider.discovery"),
        ("alias_call", _) => Some("laravel-hashids.facade.alias"),
        (
            "facade_call",
            Some(
                "getDefaultConnection"
                | "setDefaultConnection"
                | "getConnections"
                | "reconnect"
                | "getFactory",
            ),
        ) => Some("laravel-hashids.facade.manager-methods"),
        ("handle_class", _) => match php["ok"].as_str() {
            Some("Vinkla\\Hashids\\HashidsFactory") => Some("laravel-hashids.provider.factory"),
            // PHP's probe subclass stands for an extension's connection.
            Some("Conformance\\ProbeHashids") => Some("laravel-hashids.manager.extend"),
            _ => None,
        },
        _ => None,
    }
}

// ------------------------------------------------------------------------------------------ divergences

/// What this crate gave where it differs from PHP.
#[derive(Debug, Clone, PartialEq)]
enum Expect {
    Value(Value),
    /// A handle, where PHP threw.
    Handle,
    Refused(Refusal),
}

/// Every step whose result differs from PHP's, with what this crate gives there: `(group, case,
/// step, result)`. A `diverged` ability changes the steps listed here, and nothing else. A listed
/// step that matches PHP again, or that gives something else, fails the test.
static DIVERGENCES: std::sync::LazyLock<Vec<(&'static str, &'static str, usize, Expect)>> =
    std::sync::LazyLock::new(|| {
        vec![
            // PHP ships an `alternative` connection with example values; this crate doesn't.
            (
                "config",
                "alternative-values",
                0,
                Expect::Refused(Refusal::NotConfigured(String::from("alternative"))),
            ),
            // A length that isn't a non-negative integer has no place in a typed setting.
            (
                "config",
                "length-negative",
                0,
                Expect::Refused(Refusal::Unrepresentable(String::from(
                    "connection `main`: the length is -3",
                ))),
            ),
            (
                "factory",
                "make-length-negative",
                1,
                Expect::Refused(Refusal::Unrepresentable(String::from("the length is -1"))),
            ),
            // `alternative` isn't configured here; PHP throws `TypeError` on its placeholder length.
            (
                "config",
                "length-placeholder",
                0,
                Expect::Refused(Refusal::NotConfigured(String::from("alternative"))),
            ),
            (
                "config",
                "length-placeholder-as-default",
                1,
                Expect::Refused(Refusal::NotConfigured(String::from("alternative"))),
            ),
            // PHP reads `'0'` as no name; here it's a connection's name, with its own salt.
            (
                "manager",
                "connection-zero-name",
                0,
                Expect::Refused(Refusal::NotConfigured(String::from("0"))),
            ),
            (
                "manager",
                "connection-zero-name-configured",
                1,
                Expect::Value(json!({"class": HASHIDS, "salt": "zero", "min_hash_length": 0})),
            ),
            // PHP reads the name with dot notation and crashes; here the name is literal.
            (
                "manager",
                "connection-config-truthy-scalar",
                0,
                Expect::Refused(Refusal::NotConfigured(String::from("main.salt"))),
            ),
            (
                "manager",
                "connection-config-array-value",
                0,
                Expect::Refused(Refusal::NotConfigured(String::from("main.salt"))),
            ),
            // The default connection (`main`) isn't configured, so the manager isn't built.
            (
                "manager",
                "connection-dot-name",
                0,
                Expect::Refused(Refusal::NotConfigured(String::from("main"))),
            ),
            // Connections are never forgotten or rebuilt.
            ("manager", "disconnect", 5, Expect::Value(json!(true))),
            // The container's `Hashids` is a singleton, not a fresh copy at each resolve.
            (
                "provider",
                "connection-new-after-reconnect",
                3,
                Expect::Value(json!(true)),
            ),
            // The container's `Hashids` is a copy of the manager's connection, not that instance.
            (
                "provider",
                "connection-is-the-managers",
                2,
                Expect::Value(json!(false)),
            ),
            // The default connection is fixed when the manager is built.
            ("manager", "default-set", 2, Expect::Value(json!("main"))),
            ("manager", "default-set", 3, Expect::Value(json!("jR"))),
            ("manager", "default-set", 4, Expect::Value(json!("main"))),
            (
                "provider",
                "connection-follows-default",
                3,
                Expect::Value(json!({"class": HASHIDS, "salt": "", "min_hash_length": 0})),
            ),
            ("facade", "set-default-connection", 2, Expect::Value(json!("jR"))),
            // The facade's `connection()` is a copy of the manager's connection, not that instance.
            ("facade", "root-is-manager", 3, Expect::Value(json!(false))),
            // No `extend()`: the connection is the one built from its settings.
            (
                "manager",
                "extend-by-name",
                2,
                Expect::Value(json!({"class": HASHIDS, "salt": "", "min_hash_length": 0})),
            ),
            (
                "manager",
                "extend-by-driver",
                2,
                Expect::Value(json!({"class": HASHIDS, "salt": "x", "min_hash_length": 0})),
            ),
            (
                "manager",
                "extend-name-before-driver",
                3,
                Expect::Value(json!({"class": HASHIDS, "salt": "x", "min_hash_length": 0})),
            ),
            // PHP gives a value above `PHP_INT_MAX` back as a decimal string; this crate as the integer.
            (
                "facade",
                "u64-max",
                0,
                Expect::Value(json!([18446744073709551615_u64])),
            ),
            (
                "facade",
                "u64-max-twice",
                1,
                Expect::Value(json!([18446744073709551615_u64, 18446744073709551615_u64])),
            ),
        ]
    });

/// The listed divergences that belong to another ability than their case's: `(group, case, ability)`.
const DOCUMENTED_BY: &[(&str, &str, &str)] = &[
    (
        "factory",
        "make-length-negative",
        "hashids.construct.min-hash-length.limits",
    ),
    (
        "facade",
        "set-default-connection",
        "laravel-hashids.facade.manager-methods",
    ),
    ("facade", "root-is-manager", "laravel-hashids.provider.connection"),
    ("facade", "u64-max", "hashids.decode.big"),
    ("facade", "u64-max-twice", "hashids.decode.big"),
];

thread_local! {
    /// The listed steps this thread saw differ, so a listed step that matches PHP is noticed.
    static SEEN_DIVERGENCES: std::cell::RefCell<BTreeSet<(String, String, usize)>> =
        const { std::cell::RefCell::new(BTreeSet::new()) };
}

/// Whether a step of a case is listed in [`DIVERGENCES`].
fn listed(group: &str, id: &str, step: usize) -> Option<&'static Expect> {
    DIVERGENCES
        .iter()
        .find(|(listed_group, listed_id, listed_step, _)| {
            *listed_group == group && *listed_id == id && *listed_step == step
        })
        .map(|(_, _, _, expect)| expect)
}

/// Whether a step is listed in [`DIVERGENCES`], whatever it gives.
fn is_listed(group: &str, id: &str, step: usize) -> bool {
    listed(group, id, step).is_some()
}

// ------------------------------------------------------------------------------------------------- case

/// Which manager a connection handle looks its connection up in.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Source {
    /// The application's.
    App,
    /// A second one, the handle at that index.
    Second(usize),
}

/// What a step returned, as this crate sees it.
#[derive(Debug, Clone)]
enum Handle {
    /// The application's manager.
    Manager,
    /// A second manager, from `manager_new`.
    Second(Arc<HashidsManager>),
    /// A connection by name in a manager, or a copy of one a step was given (`copy`): the
    /// container's `Hashids`, or the facade's `connection()`.
    Connection {
        source: Source,
        name: String,
        copy: Option<Arc<Hashids>>,
    },
    /// A connection built on its own, with the settings it was built from.
    Built {
        options: Box<Options>,
        instance: Arc<Hashids>,
    },
    /// The application's config section.
    Config,
}

/// One case: its steps, PHP's results and the handles the steps created.
struct Case {
    group: String,
    id: String,
    ability: String,
    steps: Vec<Value>,
    application: Option<Application>,
    /// The application's section as it holds it.
    section: Section,
    /// Index 0 is unused: `h1` is the application's manager.
    handles: Vec<Option<Handle>>,
    /// The step that created each handle; `usize::MAX` for `h1`.
    created: Vec<usize>,
    built: Option<Built>,
    /// The steps left to a divergence `parity.toml` documents.
    diverged: usize,
}

fn connection_name(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(name)) => name.clone(),
        Some(other) => panic!("a connection name: {other}"),
    }
}

/// An argument as PHP received it: `{"$step": n}` becomes the value PHP's step `n` returned.
fn argument(steps: &[Value], value: &Value) -> Value {
    match value.get("$step") {
        Some(Value::Number(index)) => {
            let index = usize::try_from(index.as_u64().expect("a step index")).unwrap();
            steps[index]["php"]["ok"].clone()
        }
        _ => value.clone(),
    }
}

/// What PHP's `encode()` was given, as this crate can give it: an integer, or a digit string
/// without a leading zero, which is the number it spells up to `u64::MAX`.
fn number(value: &Value) -> Result<u64, String> {
    match value {
        Value::Number(number) => number
            .as_u64()
            .ok_or_else(|| format!("{value} isn't a whole number this crate takes")),
        Value::String(text)
            if !text.is_empty()
                && !text.starts_with('0')
                && text.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            text.parse().map_err(|_| format!("{text} is above u64::MAX"))
        }
        _ => Err(format!("{value} isn't a number")),
    }
}

fn numbers(args: &[Value]) -> Result<Vec<u64>, String> {
    args.iter().map(number).collect()
}

/// What a facade function returned.
enum Facade {
    Value(Value),
    Connection(Arc<Hashids>),
}

async fn facade_call(method: &str, args: &[Value]) -> laravel::Result<Facade> {
    let text = |index: usize| args.get(index).and_then(Value::as_str).unwrap_or("").to_owned();
    Ok(match method {
        "encode" => Facade::Value(Value::String(
            laravel_rust_hashids::encode(&numbers(args).map_err(laravel::Error::msg)?).await?,
        )),
        "decode" => Facade::Value(Value::Array(
            laravel_rust_hashids::decode(&text(0))
                .await?
                .into_iter()
                .map(Value::from)
                .collect(),
        )),
        "encodeHex" => Facade::Value(Value::String(laravel_rust_hashids::encode_hex(&text(0)).await?)),
        "decodeHex" => Facade::Value(Value::String(laravel_rust_hashids::decode_hex(&text(0)).await?)),
        "connection" => Facade::Connection(Arc::new(laravel_rust_hashids::connection(&text(0)).await?)),
        _ => unreachable!("a facade function"),
    })
}

/// An application with the provider and, when the case sets one, its config. Without a config the
/// provider's own defaults stand. The environment says nothing about hashids.
fn application(config: Option<HashidsConfig>) -> Application {
    let builder = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("HASHIDS_CONNECTION", ""),
            ("HASHIDS_SALT", ""),
            ("HASHIDS_LENGTH", ""),
            ("HASHIDS_ALPHABET", ""),
        ])
        .with_providers(|providers| {
            providers.add(HashidsServiceProvider::new());
        });
    match config {
        Some(config) => builder
            .with_config(move |application, _| {
                application.set(config);
            })
            .create(),
        None => builder.create(),
    }
}

/// The section an application holds.
fn section_of(config: &HashidsConfig) -> Section {
    Section {
        default: Ok(config.default.clone()),
        connections: config
            .connections
            .iter()
            .map(|(name, options)| (name.clone(), Ok(options.clone())))
            .collect(),
    }
}

/// What PHP's config has that this crate's section doesn't, by its path in a `config_get` result:
/// the shipped `alternative` connection, and the `driver` key of a connection. Each is a `diverged`
/// ability in `parity.toml` (`laravel-hashids.config.connections.alternative`,
/// `laravel-hashids.config.connection.driver`).
const CONFIG_ABSENT: &[&str] = &["alternative", "connections.alternative", "driver"];

/// What this crate's config has that PHP's doesn't: every connection's settings always carry
/// their length and alphabet, where PHP's array has only what was written to it
/// (`laravel-hashids.config.merge`).
const CONFIG_EXTRA: &[&str] = &["length", "alphabet"];

/// What PHP's `inspect` shows beyond a connection's settings: tables the core crate's own tests
/// check, each a `diverged` ability in `parity.toml` (`hashids.math.extension`,
/// `hashids.constants`, `hashids.shuffle.cache`).
const INSPECT_ABSENT: &[&str] = &[
    "interface",
    "math",
    "alphabet",
    "seps",
    "guards",
    "shuffle_cache_size",
];

/// PHP's value with what this crate doesn't have left out, where `parity.toml` says so: a key this
/// crate's value lacks is left out only at a path in `absent`. Any other fails the test.
fn strip(php: &Value, port: &Value, path: &str, absent: &[&str]) -> Value {
    match (php, port) {
        (Value::Object(fields), Value::Object(port)) => {
            let mut out = Map::new();
            for (key, value) in fields {
                let path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                match port.get(key) {
                    Some(port_value) => {
                        out.insert(key.clone(), strip(value, port_value, &path, absent));
                    }
                    None if path.ends_with("alternative") && absent.contains(&path.as_str()) => assert!(
                        value["salt"] == "your-salt-string" && value["length"] == "your-length-integer",
                        "PHP's `alternative` connection changed: {value}"
                    ),
                    None if absent.contains(&path.as_str()) => {}
                    None => panic!("PHP's value has `{path}`, which this crate's doesn't: {value}"),
                }
            }
            Value::Object(out)
        }
        _ => php.clone(),
    }
}

/// A value of this crate restricted to the keys PHP's value has. A key PHP's value lacks is left
/// out only when `extra` names it; any other fails the test.
fn within(value: &Value, shape: &Value, extra: &[&str]) -> Value {
    match (value, shape) {
        (Value::Object(fields), Value::Object(shape)) => Value::Object(
            fields
                .iter()
                .filter_map(|(key, value)| match shape.get(key) {
                    Some(shape) => Some((key.clone(), within(value, shape, extra))),
                    None if extra.contains(&key.as_str()) => None,
                    None => panic!("this crate's value has `{key}`, which PHP's doesn't: {value}"),
                })
                .collect(),
        ),
        _ => value.clone(),
    }
}

/// PHP's `inspect` of the base connection, with the class this crate's type has in its place.
fn as_port_class(expected: Value) -> Value {
    match expected["class"].as_str() {
        Some("Hashids\\Hashids") => {
            let mut expected = expected;
            expected["class"] = json!(HASHIDS);
            expected
        }
        _ => expected,
    }
}

fn cases(group: &str) -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../conformance/fixtures/cases")
        .join(format!("{group}.json"));
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let file: Value =
        serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let cases = file["cases"]
        .as_array()
        .expect("a case file holds an array of cases")
        .clone();
    assert!(!cases.is_empty(), "{}: no cases", path.display());
    cases
}

impl Case {
    fn context(&self, step: usize) -> String {
        format!(
            "{}/{} step {step} ({}), ability {}",
            self.group, self.id, self.steps[step]["call"], self.ability
        )
    }

    /// The handle a step works on: `h1` unless its target says `{"$step": n}`. `None` when that
    /// step returned no handle.
    fn target(&self, step: usize) -> Option<usize> {
        let Value::Object(reference) = &self.steps[step]["target"] else {
            return Some(1);
        };
        let created = usize::try_from(reference["$step"].as_u64().expect("$step")).unwrap();
        (1..self.created.len()).find(|handle| self.created[*handle] == created)
    }

    /// The step a reference names: `{"$step": n}`, or `{"handle": "hN"}`, which is the step PHP
    /// first returned that handle at. Anything else refers to nothing.
    fn referenced(&self, value: &Value) -> Option<usize> {
        match value.get("$step") {
            Some(Value::Number(index)) => Some(usize::try_from(index.as_u64().expect("$step")).unwrap()),
            _ => {
                let name = value.get("handle")?.as_str()?;
                (0..self.steps.len()).find(|step| self.steps[*step]["php"]["ok"]["handle"] == name)
            }
        }
    }

    /// The handle for what step `n` returned, when this crate returned one.
    fn handle_for(&self, created: usize) -> Option<usize> {
        (1..self.created.len())
            .find(|handle| self.created[*handle] == created)
            .filter(|handle| self.handles[*handle].is_some())
    }

    /// The steps a step needed a handle from and didn't get one: those its target and its arguments
    /// reference, where this crate returned no handle.
    fn unreturned(&self, step: usize) -> Vec<usize> {
        let mut values = Vec::new();
        if let Some(target) = self.steps[step]["target"].as_object() {
            values.push(Value::Object(target.clone()));
        }
        if let Some(args) = self.steps[step]["args"].as_array() {
            values.extend(args.iter().cloned());
        }
        values
            .iter()
            .filter_map(|value| self.referenced(value))
            .filter(|created| self.handle_for(*created).is_none())
            .collect()
    }

    /// Notes that a step created the next handle.
    fn created(&mut self, step: usize, handle: Option<Handle>) {
        self.handles.push(handle);
        self.created.push(step);
    }

    /// The application's manager. With an application, boot says the same thing as the manager's
    /// constructor; without one, PHP's config has a value this crate's can't hold.
    async fn built(&mut self) -> Built {
        if self.built.is_none() {
            let (group, id) = (self.group.clone(), self.id.clone());
            let built = match self.application.as_ref() {
                Some(application) => match application.boot().await {
                    Ok(()) => Built::Manager(application.resolve::<HashidsManager>().await.into()),
                    Err(boot) => {
                        let config = self
                            .section
                            .port_config()
                            .expect("an application holds a section this crate can express");
                        let error = HashidsManager::new(&config)
                            .expect_err("the application didn't boot, so its manager isn't built");
                        assert!(
                            boot.to_string().contains(&error.to_string()),
                            "{group}/{id}: boot failed with `{boot}` where the manager says {error}"
                        );
                        Built::Refused {
                            error,
                            boot: boot.to_string(),
                        }
                    }
                },
                None => Built::Unrepresentable(self.section.problem().expect("a problem")),
            };
            self.built = Some(built);
        }
        self.built.clone().expect("built")
    }

    /// A connection by name in the manager `source` names.
    fn connection_of(&self, source: Source, name: &str) -> Result<&Hashids, Refusal> {
        match source {
            Source::App => self.built.as_ref().expect("built").connection(name),
            Source::Second(owner) => match self.handles[owner].as_ref().expect("a handle") {
                Handle::Second(manager) => manager.connection(name).map_err(Refusal::from),
                other => panic!("a second manager, not {other:?}"),
            },
        }
    }

    /// The connection a handle stands for: the instance itself, where this crate keeps one.
    fn instance(&self, handle: usize) -> Option<&Hashids> {
        match self.handles[handle].as_ref()? {
            Handle::Connection {
                source,
                name,
                copy: Some(copy),
            } => {
                // A copy of the connection of that name: the same settings and hashes, never the
                // instance a manager keeps (laravel-hashids.provider.connection).
                let kept = self
                    .connection_of(*source, name)
                    .expect("the connection a copy was made from");
                assert!(
                    !std::ptr::eq(copy.as_ref(), kept),
                    "{}/{id}: the container or the facade gave the manager's own instance",
                    self.group,
                    id = self.id
                );
                assert_eq!(copy.encode_one(1), kept.encode_one(1));
                assert_eq!(copy.min_length(), kept.min_length());
                Some(copy)
            }
            Handle::Connection { source, name, .. } => self.connection_of(*source, name).ok(),
            Handle::Built { instance, .. } => Some(instance),
            _ => None,
        }
    }

    /// A connection to call, as this crate holds it.
    fn connection(&self, handle: usize) -> Result<Hashids, Refusal> {
        match self.instance(handle) {
            Some(instance) => Ok(instance.clone()),
            None => match self.built.as_ref().and_then(Built::refusal) {
                Some(refusal) => Err(refusal),
                None => panic!("{}/{}: no connection to call", self.group, self.id),
            },
        }
    }

    /// What PHP's `inspect` shows for a connection of this crate, read from where its settings
    /// are: the options it was built from, or the application's config. The instance must give the
    /// hashes of those settings.
    fn inspect(&self, handle: usize) -> Result<Value, Refusal> {
        let instance = self.instance(handle).expect("a connection handle");
        let (salt, alphabet) = match self.handles[handle].as_ref().expect("a handle") {
            Handle::Built { options, .. } => (options.salt.clone(), options.alphabet.clone()),
            Handle::Connection { name, .. } => {
                // A copy was made from the connection of that name, so its settings are that
                // connection's.
                let options = self.options(name)?;
                (options.salt, options.alphabet)
            }
            other => panic!("a connection, not {other:?}"),
        };
        let expected = Options::new()
            .salt(&salt)
            .min_length(instance.min_length())
            .alphabet(alphabet)
            .build()
            .expect("settings this crate accepts");
        assert_eq!(
            expected.encode_one(1),
            instance.encode_one(1),
            "{}/{}: the instance isn't built from the settings reported for it",
            self.group,
            self.id
        );
        Ok(json!({
            "class": HASHIDS,
            "salt": salt,
            "min_hash_length": instance.min_length(),
        }))
    }

    /// The handle an argument of `same` names: `{"$step": n}` is what step `n` returned, and
    /// `{"handle": "h1"}` is the application's manager.
    fn handle_of(&self, value: &Value) -> Option<usize> {
        match value.get("handle").and_then(Value::as_str) {
            Some("h1") => Some(1),
            _ => self
                .referenced(value)
                .and_then(|created| self.handle_for(created)),
        }
    }

    /// PHP's `===` for two handles: whether this crate has the very same instance.
    fn same(&self, first: usize, second: usize) -> Option<bool> {
        use Handle::*;
        match (self.handles[first].as_ref()?, self.handles[second].as_ref()?) {
            (Manager, Manager) | (Config, Config) => Some(true),
            (Second(first), Second(second)) => Some(Arc::ptr_eq(first, second)),
            _ => Some(match (self.instance(first), self.instance(second)) {
                (Some(first), Some(second)) => std::ptr::eq(first, second),
                _ => false,
            }),
        }
    }

    /// A connection's settings as the application holds them, or why there are none.
    fn options(&self, name: &str) -> Result<Options, Refusal> {
        self.section.options(name).map_err(|why| {
            if why.starts_with("this crate configures no connection") {
                Refusal::NotConfigured(name.to_owned())
            } else {
                Refusal::Unrepresentable(why)
            }
        })
    }

    /// The config value this crate holds, in PHP's shape, for a `config_get` key.
    fn port_config(&self, key: Option<&Value>) -> Result<Value, Refusal> {
        let key = match key {
            None | Some(Value::Null) => "",
            Some(Value::String(key)) => key.strip_prefix("hashids").unwrap_or(key),
            Some(other) => panic!("a config key: {other}"),
        };
        let parts: Vec<&str> = key
            .trim_start_matches('.')
            .split('.')
            .filter(|part| !part.is_empty())
            .collect();
        let connection = |options: &Options| {
            json!({
                "salt": options.salt,
                "length": options.min_length,
                "alphabet": options.alphabet,
            })
        };
        let mut connections = Map::new();
        for (name, settings) in &self.section.connections {
            match settings {
                Ok(options) => {
                    connections.insert(name.clone(), connection(options));
                }
                Err(why) => {
                    return Err(Refusal::Unrepresentable(format!("connection `{name}`: {why}")));
                }
            }
        }
        let default = self.section.default.clone().map_err(Refusal::Unrepresentable)?;
        Ok(match parts.as_slice() {
            [] => json!({"default": default, "connections": connections}),
            ["default"] => json!(default),
            ["connections"] => Value::Object(connections),
            ["connections", name] => connection(&self.options(name)?),
            ["connections", name, field] => match *field {
                "salt" => json!(self.options(name)?.salt),
                "length" => json!(self.options(name)?.min_length),
                "alphabet" => json!(self.options(name)?.alphabet),
                _ => Value::Null,
            },
            _ => {
                return Err(Refusal::Unrepresentable(format!(
                    "`{key}` isn't a key this crate's config has"
                )));
            }
        })
    }

    /// A step nothing can run. `parity.toml` must say why: the ability `documents` names, or the
    /// divergence that kept an earlier step from returning what this step needed.
    fn leave(&mut self, step: usize, diverged: &BTreeSet<String>) -> Outcome {
        let context = self.context(step);
        let current = &self.steps[step];
        let call = current["call"].as_str().expect("a call");
        let args = current["args"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        let documents_row = |call: &str, args: &[Value], php: &Value| {
            documents(call, args, php).is_some_and(|row| diverged.contains(row))
        };
        let documented = documents_row(call, args, &current["php"]);
        let unreturned = self.unreturned(step).into_iter().any(|creator| {
            let created = &self.steps[creator];
            documents_row(
                created["call"].as_str().expect("a call"),
                created["args"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                &created["php"],
            ) || is_listed(&self.group, &self.id, creator)
        });
        assert!(
            documented || unreturned,
            "{context}: nothing can run this step, and no divergence in parity.toml says why"
        );
        self.diverged += 1;
        Outcome::Left
    }

    /// Records a difference from PHP. Only a step in [`DIVERGENCES`] may differ, and it must give
    /// what it lists.
    fn permits(&mut self, step: usize, actual: Expect, context: &str) {
        let expected = listed(&self.group, &self.id, step).unwrap_or_else(|| {
            panic!(
                "{context}: {actual:?} differs from PHP, and no divergence in parity.toml covers this step"
            )
        });
        assert_eq!(
            expected, &actual,
            "{context}: the divergence changed. parity.toml says why this step differs; DIVERGENCES must say what this crate gives"
        );
        SEEN_DIVERGENCES.with(|seen| {
            seen.borrow_mut()
                .insert((self.group.clone(), self.id.clone(), step))
        });
    }

    /// Compares this crate's result with PHP's. `Ok(None)` is a handle: PHP must have returned one too.
    fn judge(
        &mut self,
        step: usize,
        ours: Result<Option<Value>, Refusal>,
        expected: &Value,
        php: &Value,
    ) -> Outcome {
        let context = self.context(step);
        let php_ok = php.get("ok");
        let difference = match &ours {
            Ok(Some(value)) if php_ok.is_some() && value == expected => {
                return Outcome::Checked;
            }
            Ok(Some(value)) => Expect::Value(value.clone()),
            Ok(None) if php_ok.is_some() => return Outcome::Checked,
            Ok(None) => Expect::Handle,
            Err(refusal) if php_ok.is_none() && refusal.agrees(php) => return Outcome::Checked,
            Err(refusal) => Expect::Refused(refusal.clone()),
        };
        self.permits(step, difference, &context);
        Outcome::Left
    }

    /// `provider_resolve`: what the container gives, as the handle it stands for.
    async fn resolve(&mut self, binding: &str) -> Result<Handle, Refusal> {
        let built = self.built().await;
        if !matches!(built, Built::Manager(_)) {
            return Err(built.refusal().expect("the manager wasn't built"));
        }
        let (group, id) = (self.group.clone(), self.id.clone());
        let application = self
            .application
            .as_ref()
            .expect("a provider step needs an application");
        Ok(match binding {
            "hashids" | "Vinkla\\Hashids\\HashidsManager" => {
                let first: Arc<HashidsManager> = application.resolve::<HashidsManager>().await.into();
                let Built::Manager(second) = &built else {
                    unreachable!("the manager was built")
                };
                assert!(
                    Arc::ptr_eq(&first, second),
                    "{group}/{id}: the manager is a singleton"
                );
                Handle::Manager
            }
            "hashids.connection" | "Hashids\\Hashids" => {
                let first: Arc<Hashids> = application.resolve::<Hashids>().await.into();
                let second: Arc<Hashids> = application.resolve::<Hashids>().await.into();
                assert!(
                    Arc::ptr_eq(&first, &second),
                    "{group}/{id}: `Hashids` is a singleton"
                );
                // A copy of the manager's default connection as it was at boot: the same settings and
                // hashes, not the same instance (laravel-hashids.provider.connection).
                let default = built
                    .connection(&built.default_name())
                    .expect("the default connection");
                assert_eq!(first.min_length(), default.min_length());
                assert_eq!(first.encode_one(1), default.encode_one(1));
                assert!(
                    !std::ptr::eq(first.as_ref(), default),
                    "{group}/{id}: `Inject<Hashids>` is the manager's own instance; \
                     laravel-hashids.provider.connection says it is a copy"
                );
                Handle::Connection {
                    source: Source::App,
                    name: built.default_name(),
                    copy: Some(first),
                }
            }
            _ => unreachable!("a container binding: {binding}"),
        })
    }

    /// A handle for the connection `name` in the manager `source` names, as the next handle.
    fn note_connection(&mut self, step: usize, source: Source, name: &str) {
        let default = match source {
            Source::App => self.built.as_ref().expect("built").default_name(),
            Source::Second(owner) => match self.handles[owner].as_ref().expect("a handle") {
                Handle::Second(manager) => manager.default_name().to_owned(),
                other => panic!("a second manager, not {other:?}"),
            },
        };
        let name = if name.is_empty() { default } else { name.to_owned() };
        self.created(
            step,
            Some(Handle::Connection {
                source,
                name,
                copy: None,
            }),
        );
    }

    async fn step(&mut self, step: usize, diverged: &BTreeSet<String>) -> Outcome {
        let current = self.steps[step].clone();
        let call = current["call"].as_str().expect("a call").to_owned();
        let args: Vec<Value> = current["args"].as_array().cloned().unwrap_or_default();
        let php = current["php"].clone();
        let context = self.context(step);
        // A step works with what an earlier step returned.
        let target = self.target(step);
        if matches!(
            call.as_str(),
            "inspect" | "encode" | "handle_class" | "manager_create_connection" | "manager_make_connection"
        ) && target.is_none_or(|target| self.handles[target].is_none())
        {
            return self.leave(step, diverged);
        }
        let target = target.unwrap_or(1);
        let php_ok = &php["ok"];

        match call.as_str() {
            "config_get" => {
                let port = self.port_config(args.first());
                let expected = port
                    .as_ref()
                    .ok()
                    .map(|port| strip(php_ok, port, "", CONFIG_ABSENT))
                    .unwrap_or_else(|| php_ok.clone());
                let ours = port.map(|port| Some(within(&port, php_ok, CONFIG_EXTRA)));
                self.judge(step, ours, &expected, &php)
            }
            "manager_default_get" => {
                let ours = match self.built().await {
                    Built::Manager(manager) => json!(manager.default_name()),
                    // PHP reads the name from the config, whatever the connections are.
                    _ => json!(self.section.default.clone().unwrap_or_default()),
                };
                self.judge(step, Ok(Some(ours)), php_ok, &php)
            }
            "manager_connection" | "manager_make_connection" => {
                self.built().await;
                let name = connection_name(args.first());
                let source = match self.handles[target].as_ref() {
                    Some(Handle::Second(_)) if call == "manager_make_connection" => Source::Second(target),
                    _ => Source::App,
                };
                let ours = self.connection_of(source, &name).map(|_| ());
                if ours.is_ok() {
                    self.note_connection(step, source, &name);
                } else {
                    self.created(step, None);
                }
                self.judge(step, ours.map(|_| None), php_ok, &php)
            }
            "manager_connection_config" => {
                let name = match connection_name(args.first()) {
                    name if name.is_empty() => self.section.default.clone().unwrap_or_default(),
                    name => name,
                };
                let ours = self
                    .section
                    .options(&name)
                    .map(|options| json!({"salt": options.salt, "length": options.min_length}))
                    .map_err(|why| {
                        if why.starts_with("this crate configures no connection") {
                            Refusal::NotConfigured(name.clone())
                        } else {
                            Refusal::Unrepresentable(why)
                        }
                    });
                let expected = ours
                    .as_ref()
                    .ok()
                    .map(|port| strip(php_ok, port, "", &["name"]))
                    .unwrap_or_else(|| php_ok.clone());
                let ours = ours.map(|port| Some(within(&port, php_ok, &[])));
                self.judge(step, ours, &expected, &php)
            }
            "manager_connections" => {
                if let Built::Manager(manager) = self.built().await {
                    for name in php_ok.as_array().into_iter().flatten().filter_map(Value::as_str) {
                        assert!(
                            manager.connection(name).is_ok(),
                            "{context}: PHP built `{name}`, which this crate doesn't configure"
                        );
                    }
                }
                self.leave(step, diverged)
            }
            "inspect" => {
                let ours = self.inspect(target);
                let expected = ours
                    .as_ref()
                    .ok()
                    .map(|port| as_port_class(strip(php_ok, port, "", INSPECT_ABSENT)))
                    .unwrap_or_else(|| php_ok.clone());
                let ours = ours.map(|port| Some(within(&port, php_ok, &[])));
                self.judge(step, ours, &expected, &php)
            }
            "encode" => {
                let ours = self
                    .connection(target)
                    .and_then(|connection| match numbers(&args) {
                        Ok(numbers) => connection
                            .encode(&numbers)
                            .map(Value::String)
                            .map_err(|why| Refusal::Core(why.to_string())),
                        Err(why) => Err(Refusal::Core(why)),
                    });
                self.judge(step, ours.map(Some), php_ok, &php)
            }
            "same" => {
                let first = self.handle_of(&args[0]);
                let second = self.handle_of(&args[1]);
                match (first, second) {
                    (Some(first), Some(second)) => {
                        let ours = json!(self.same(first, second).expect("two handles this crate returned"));
                        self.judge(step, Ok(Some(ours)), php_ok, &php)
                    }
                    _ => self.leave(step, diverged),
                }
            }
            // PHP's factory: `Options::build` stands in for it, and no handle does.
            "provider_resolve"
                if args[0]
                    .as_str()
                    .is_some_and(|binding| binding == "hashids.factory" || binding.ends_with("Factory")) =>
            {
                self.created(step, None);
                self.leave(step, diverged)
            }
            "provider_resolve" => {
                let ours = self.resolve(args[0].as_str().expect("a container binding")).await;
                self.created(step, ours.clone().ok());
                self.judge(step, ours.map(|_| None), php_ok, &php)
            }
            "handle_class" => {
                let class = match self.handles[target].as_ref().expect("a handle") {
                    Handle::Manager | Handle::Second(_) => MANAGER,
                    Handle::Connection { .. } | Handle::Built { .. } => HASHIDS,
                    Handle::Config => "laravel_rust_hashids::HashidsConfig",
                };
                // PHP's probe subclass stands for a second manager, and for a class that is only named.
                let expected = match (php_ok.as_str(), class) {
                    (Some("Vinkla\\Hashids\\HashidsManager" | "Conformance\\ProbeManager"), MANAGER)
                    | (Some("Hashids\\Hashids"), HASHIDS) => json!(class),
                    _ => php_ok.clone(),
                };
                self.judge(step, Ok(Some(json!(class))), &expected, &php)
            }
            "manager_new" => {
                // A second manager, from the config the application holds.
                let ours = match self.built().await {
                    Built::Manager(_) => {
                        let config = self
                            .section
                            .port_config()
                            .expect("the application's manager was built from this section");
                        Ok(Handle::Second(Arc::new(
                            HashidsManager::new(&config).expect("the manager's own settings"),
                        )))
                    }
                    other => Err(other.refusal().expect("a refusal")),
                };
                self.created(step, ours.clone().ok());
                self.judge(step, ours.map(|_| None), php_ok, &php)
            }
            "factory_make" | "manager_create_connection" => {
                let ours = settings(&args[0])
                    .map_err(Refusal::Unrepresentable)
                    .and_then(|options| {
                        options
                            .build()
                            .map_err(Refusal::Invalid)
                            .map(|instance| Handle::Built {
                                options: Box::new(options.clone()),
                                instance: Arc::new(instance),
                            })
                    });
                self.created(step, ours.clone().ok());
                self.judge(step, ours.map(|_| None), php_ok, &php)
            }
            "manager_call" => {
                let method = args[0].as_str().expect("a method").to_owned();
                if method == "connection" {
                    let name = connection_name(args.get(1));
                    let built = self.built().await;
                    let ours = built.connection(&name).map(|_| ());
                    if ours.is_ok() {
                        self.note_connection(step, Source::App, &name);
                    } else {
                        self.created(step, None);
                    }
                    return self.judge(step, ours.map(|_| None), php_ok, &php);
                }
                let built = self.built().await;
                let rest: Vec<Value> = args[1..]
                    .iter()
                    .map(|value| argument(&self.steps, value))
                    .collect();
                let text = |index: usize| rest[index].as_str().expect("text").to_owned();
                let core = |result: Result<Value, laravel_rust_hashids::Error>| {
                    result.map_err(|why| Refusal::Core(why.to_string()))
                };
                let ours: Result<Value, Refusal> = match (&built, method.as_str()) {
                    (Built::Manager(manager), "encode") => match numbers(&rest) {
                        Ok(numbers) => core(manager.encode(&numbers).map(Value::String)),
                        Err(why) => Err(Refusal::Core(why)),
                    },
                    (Built::Manager(manager), "decode") => core(
                        manager
                            .decode(&text(0))
                            .map(|numbers| Value::Array(numbers.into_iter().map(Value::from).collect())),
                    ),
                    (Built::Manager(manager), "encodeHex") => {
                        core(manager.encode_hex(&text(0)).map(Value::String))
                    }
                    (Built::Manager(manager), "decodeHex") => {
                        core(manager.decode_hex(&text(0)).map(Value::String))
                    }
                    (_, "encode" | "decode" | "encodeHex" | "decodeHex") => {
                        Err(built.refusal().expect("a refusal"))
                    }
                    // PHP's `Error` for an undefined method: the compiler refuses it here.
                    _ => {
                        assert_eq!(php["throws"]["class"], "Error", "{context}: {php}");
                        return Outcome::Checked;
                    }
                };
                self.judge(step, ours.map(Some), php_ok, &php)
            }
            "manager_config" => {
                self.created(step, Some(Handle::Config));
                self.judge(step, Ok(None), php_ok, &php)
            }
            "facade_call" => {
                let method = args[0].as_str().expect("a method").to_owned();
                if !matches!(
                    method.as_str(),
                    "encode" | "decode" | "encodeHex" | "decodeHex" | "connection"
                ) {
                    return self.leave(step, diverged);
                }
                let rest: Vec<Value> = args[1..]
                    .iter()
                    .map(|value| argument(&self.steps, value))
                    .collect();
                let ours: Result<Option<Value>, Refusal> = match self.built().await.refusal() {
                    Some(refusal) => Err(refusal),
                    None => {
                        let application = self
                            .application
                            .as_ref()
                            .expect("a facade step needs an application");
                        match application
                            .scope(async || facade_call(&method, &rest).await)
                            .await
                        {
                            Ok(Facade::Value(value)) => Ok(Some(value)),
                            Ok(Facade::Connection(copy)) => {
                                let name = connection_name(rest.first());
                                // The facade's `connection()` is a copy of the manager's connection of
                                // that name (laravel-hashids.provider.connection).
                                let default = self.built.as_ref().expect("built").default_name();
                                let name = if name.is_empty() { default } else { name };
                                self.created(
                                    step,
                                    Some(Handle::Connection {
                                        source: Source::App,
                                        name,
                                        copy: Some(copy),
                                    }),
                                );
                                Ok(None)
                            }
                            Err(error) => Err(Refusal::Facade(error.to_string())),
                        }
                    }
                };
                self.judge(step, ours, php_ok, &php)
            }
            _ => self.leave(step, diverged),
        }
    }
}

/// Whether a step was compared with PHP's result, or left to a divergence `parity.toml` documents.
#[derive(Debug)]
enum Outcome {
    Checked,
    Left,
}

async fn run(group: &str) {
    let diverged = diverged_abilities();
    let (mut checked, mut left) = (0, 0);
    for case in cases(group) {
        let id = case["id"].as_str().expect("a case id").to_owned();
        let ability = case["ability"].as_str().expect("an ability").to_owned();
        // A listed divergence belongs to a `diverged` ability: the case's own, or one that documents it.
        if DIVERGENCES
            .iter()
            .any(|(listed_group, listed_id, ..)| *listed_group == group && *listed_id == id)
        {
            let own = diverged.contains(&ability);
            let documented = DOCUMENTED_BY
                .iter()
                .find(|(by_group, by_id, _)| *by_group == group && by_id == &id)
                .is_some_and(|(_, _, by_ability)| diverged.contains(*by_ability));
            assert!(
                own || documented,
                "{group}/{id} lists a divergence, but neither its ability {ability} nor one in DOCUMENTED_BY is `diverged`"
            );
        }
        let app_config = case.get("app_config");
        let parsed = Section::from_app_config(app_config);
        let application = if app_config.is_none() {
            // Let the provider supply the shipped section, and compare it with the fixture below.
            Some(application(None))
        } else {
            parsed.port_config().map(|config| application(Some(config)))
        };
        let section = match &application {
            // The application holds the section: read it back instead of trusting what the harness meant to set.
            Some(application) => {
                let held = section_of(application.config().section::<HashidsConfig>());
                assert_eq!(
                    held, parsed,
                    "{group}/{id}: the application's section isn't the case's config"
                );
                held
            }
            None => parsed,
        };
        let mut case = Case {
            group: group.to_owned(),
            id,
            ability,
            steps: case["steps"].as_array().expect("steps").clone(),
            application,
            section,
            handles: vec![None, Some(Handle::Manager)],
            created: vec![usize::MAX, usize::MAX],
            built: None,
            diverged: 0,
        };
        for step in 0..case.steps.len() {
            match case.step(step, &diverged).await {
                Outcome::Checked => checked += 1,
                Outcome::Left => left += 1,
            }
        }
    }
    // A listed step that matched PHP is a stale entry, and one whose case isn't in the fixtures ran
    // nowhere: the fixtures are regenerated from `conformance/cases`.
    let ids = cases(group)
        .iter()
        .map(|case| case["id"].as_str().expect("a case id").to_owned())
        .collect::<BTreeSet<_>>();
    let mut seen = SEEN_DIVERGENCES.with(|seen| std::mem::take(&mut *seen.borrow_mut()));
    for (listed_group, listed_id, listed_step, _) in DIVERGENCES.iter() {
        if *listed_group != group {
            continue;
        }
        assert!(
            ids.contains(*listed_id),
            "{group}/{listed_id} is listed in DIVERGENCES and has no case"
        );
        assert!(
            seen.remove(&(group.to_owned(), (*listed_id).to_owned(), *listed_step)),
            "{group}/{listed_id} step {listed_step} matched PHP: remove it from DIVERGENCES"
        );
    }
    eprintln!("{group}: {checked} steps checked against PHP, {left} left to a documented divergence");
}

#[tokio::test]
async fn config() {
    run("config").await;
}

#[tokio::test]
async fn factory() {
    run("factory").await;
}

#[tokio::test]
async fn manager() {
    run("manager").await;
}

#[tokio::test]
async fn provider() {
    run("provider").await;
}

#[tokio::test]
async fn facade() {
    run("facade").await;
}

/// Every bridge ability in `parity.toml` is covered or a reviewed divergence.
#[test]
fn no_bridge_ability_is_planned() {
    for row in parity_toml()["ability"].as_array().expect("`[[ability]]` rows") {
        let id = row["id"].as_str().expect("an ability id");
        if id.starts_with("laravel-hashids.") {
            assert_ne!(row["status"].as_str(), Some("planned"), "{id} is still planned");
        }
    }
}
