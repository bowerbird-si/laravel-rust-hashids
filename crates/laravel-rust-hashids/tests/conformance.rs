//! The bridge's conformance cases from `conformance/fixtures/cases` (`config`, `factory`, `manager`,
//! `provider`, `facade`), run through this crate with PHP's results as the oracle. A failure names its
//! case: `group/case-id`, step and operation.
//!
//! A result that differs from PHP's is allowed only where `parity.toml` says so: the case's own
//! ability is `diverged`, an earlier step of the case was a divergence that file lists, or the
//! difference is a `diverged` ability of the library. A step nothing can run here must name the
//! `diverged` ability that says why. `src/tests.rs` and `tests/application.rs` show each replacement.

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
#[derive(Debug)]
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
#[derive(Debug, Clone)]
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
        let Some(class) = php["throws"]["class"].as_str() else {
            return false;
        };
        let message = php["throws"]["message"].as_str().unwrap_or("");
        match self {
            // PHP's default connection can be one whose placeholder values throw `TypeError`.
            Self::NotConfigured(name) => {
                message.contains(&format!("Connection [{name}] not configured")) || class == "TypeError"
            }
            Self::Invalid(ConfigError::AlphabetTooShort { .. }) => message.contains("at least 16 unique"),
            Self::Invalid(ConfigError::AlphabetSpace) => message.contains("contain spaces"),
            Self::Invalid(ConfigError::SaltLineFeed) => class == "ValueError",
            Self::Invalid(_) => false,
            Self::Unrepresentable(_) => class == "TypeError",
            Self::Core(_) => true,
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
    Manager(HashidsManager),
    Failed(ManagerError),
    Unrepresentable(String),
}

impl Built {
    fn refusal(&self) -> Option<Refusal> {
        match self {
            Self::Manager(_) => None,
            Self::Failed(error) => Some(Refusal::from(error.clone())),
            Self::Unrepresentable(why) => Some(Refusal::Unrepresentable(why.clone())),
        }
    }

    fn connection(&self, name: &str) -> Result<Hashids, Refusal> {
        match self {
            Self::Manager(manager) => manager.connection(name).cloned().map_err(Refusal::from),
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
            Self::Failed(error) => write!(f, "{error}"),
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

/// The steps nothing can run here, each with the `diverged` ability in `parity.toml` that says why.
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
            // PHP's probe subclasses stand for the protected methods of Laravel's Manager.
            Some("Conformance\\ProbeManager") => Some("laravel-hashids.manager.config-name"),
            Some("Conformance\\ProbeHashids") => Some("laravel-hashids.manager.extend"),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a step was compared with PHP's result, or left to a divergence `parity.toml` documents.
#[derive(Debug)]
enum Outcome {
    Checked,
    Left,
}

/// The steps whose result differs from PHP's because of a `diverged` ability: `(group, case, step)`.
/// Every other step must match PHP, in `diverged` cases too. A case listed here has a `diverged`
/// ability: its own, or the one [`DOCUMENTED_BY`] names.
const DIVERGENCE_STEPS: &[(&str, &str, usize)] = &[
    ("config", "alternative-values", 0),
    ("config", "length-negative", 0),
    ("factory", "make-length-negative", 1),
    ("manager", "connection-zero-name", 0),
    ("manager", "connection-zero-name-configured", 1),
    ("manager", "connection-config-array-value", 0),
    ("manager", "connection-dot-name", 0),
    ("manager", "disconnect", 5),
    ("manager", "default-set", 2),
    ("manager", "default-set", 3),
    ("manager", "default-set", 4),
    ("manager", "extend-by-name", 2),
    ("manager", "extend-by-driver", 2),
    ("manager", "extend-name-before-driver", 3),
    ("provider", "connection-new-after-reconnect", 3),
    ("provider", "connection-follows-default", 3),
    ("facade", "set-default-connection", 2),
];

/// The listed divergences that belong to another ability than their case's: `(group, case, ability)`.
const DOCUMENTED_BY: &[(&str, &str, &str)] = &[
    (
        "factory",
        "make-length-negative",
        "hashids.construct.min-hash-length.limits",
    ),
    (
        "provider",
        "connection-new-after-reconnect",
        "laravel-hashids.manager.reconnect",
    ),
    (
        "provider",
        "connection-follows-default",
        "laravel-hashids.manager.default-set",
    ),
    (
        "facade",
        "set-default-connection",
        "laravel-hashids.facade.manager-methods",
    ),
];

thread_local! {
    /// The listed steps this thread saw differ, so a listed step that matches PHP is noticed.
    static SEEN_DIVERGENCES: std::cell::RefCell<BTreeSet<(String, String, usize)>> =
        const { std::cell::RefCell::new(BTreeSet::new()) };
}

// ------------------------------------------------------------------------------------------------- case

/// What a step returned, as this crate sees it.
#[derive(Debug, Clone)]
enum Handle {
    /// The application's manager.
    Manager,
    /// A second manager, from `manager_new`.
    Second(HashidsManager),
    /// A connection of a manager, by name. The container's `Hashids` and the facade's `connection()`
    /// are the same connection.
    Connection(String),
    /// A connection built on its own, with the settings it was built from.
    Built(Options),
    /// The application's config section.
    Config,
}

/// One case: its steps, PHP's results and the handles the steps created.
struct Case {
    group: String,
    id: String,
    ability: String,
    steps: Vec<Value>,
    section: Section,
    /// Index 0 is unused: `h1` is the application's manager.
    handles: Vec<Option<Handle>>,
    /// The step that created each handle; `usize::MAX` for `h1`.
    created: Vec<usize>,
    /// The step being run.
    step: usize,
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

/// What PHP's `encode()` was given, as this crate can give it.
fn numbers(args: &[Value]) -> Result<Vec<u64>, String> {
    args.iter()
        .map(|value| value.as_u64().ok_or_else(|| format!("{value} isn't a number")))
        .collect()
}

/// What a facade function returned.
enum Facade {
    Value(Value),
    Connection(Box<Hashids>),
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
        "connection" => Facade::Connection(Box::new(laravel_rust_hashids::connection(&text(0)).await?)),
        _ => unreachable!("a facade function"),
    })
}

fn application(config: HashidsConfig) -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(HashidsServiceProvider::new());
        })
        .with_config(move |application, _| {
            application.set(config);
        })
        .create()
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

    /// The handle a step works on: `h1` by default, a handle name, or `{"$step": n}`. `None` when a
    /// `{"$step": n}` reference names a step that returned nothing.
    fn target(&self, target: &Value) -> Option<usize> {
        match target {
            Value::String(name) => name[1..]
                .parse()
                .ok()
                .filter(|handle| *handle < self.handles.len()),
            Value::Object(reference) => {
                let created = usize::try_from(reference["$step"].as_u64().expect("$step")).unwrap();
                (1..self.created.len()).find(|handle| self.created[*handle] == created)
            }
            _ => Some(1),
        }
    }

    /// Notes that a step created the next handle.
    fn created(&mut self, step: usize, handle: Option<Handle>) {
        self.handles.push(handle);
        self.created.push(step);
    }

    /// Builds the manager. With an application, its boot must say the same thing.
    async fn built(&mut self, application: Option<&Application>) -> Built {
        if self.built.is_none() {
            let built = match self.section.port_config() {
                Some(config) => match HashidsManager::new(&config) {
                    Ok(manager) => Built::Manager(manager),
                    Err(error) => Built::Failed(error),
                },
                None => Built::Unrepresentable(self.section.problem().expect("a problem")),
            };
            if let Some(application) = application {
                match application.boot().await {
                    Ok(()) => assert!(
                        matches!(built, Built::Manager(_)),
                        "{}/{}: the application booted where the manager says {built}",
                        self.group,
                        self.id
                    ),
                    Err(error) => assert!(
                        error.to_string().contains(&built.to_string()),
                        "{}/{}: boot failed with `{error}` where the manager says {built}",
                        self.group,
                        self.id
                    ),
                }
            }
            self.built = Some(built);
        }
        self.built.clone().expect("built")
    }

    /// A step nothing can run here. `parity.toml` must say why: the ability `documents` names, or the
    /// case's own ability when it is `diverged`.
    fn leave(
        &mut self,
        call: &str,
        args: &[Value],
        php: &Value,
        diverged: &BTreeSet<String>,
        context: &str,
    ) -> Outcome {
        match documents(call, args, php) {
            Some(row) => assert!(
                diverged.contains(row),
                "{context}: {row} isn't `diverged` in parity.toml"
            ),
            None => assert!(
                diverged.contains(&self.ability) || self.diverged > 0,
                "{context}: nothing checks this step, and no divergence in parity.toml says why"
            ),
        }
        self.diverged += 1;
        Outcome::Left
    }

    /// Records a difference from PHP. Only a step in [`DIVERGENCE_STEPS`] may differ: a `diverged`
    /// ability changes the steps it lists, and nothing else.
    fn permits(&mut self, difference: &str, context: &str) {
        let listed = DIVERGENCE_STEPS.contains(&(self.group.as_str(), self.id.as_str(), self.step));
        assert!(
            listed,
            "{context}: {difference}. No divergence in parity.toml covers this step"
        );
        SEEN_DIVERGENCES.with(|seen| {
            seen.borrow_mut()
                .insert((self.group.clone(), self.id.clone(), self.step))
        });
    }

    /// Compares this crate's result with PHP's. `Ok(None)` is a handle: PHP must have returned one too.
    fn judge(&mut self, ours: Result<Option<Value>, Refusal>, php: &Value, context: &str) -> Outcome {
        let difference = match &ours {
            Ok(Some(value)) if php["ok"] == *value => return Outcome::Checked,
            Ok(Some(value)) => format!("this crate gave {value} where PHP gave {}", php["ok"]),
            Ok(None) if php.get("ok").is_some() => return Outcome::Checked,
            Ok(None) => format!("this crate gave a handle where PHP gave {php}"),
            Err(refusal) if refusal.agrees(php) => return Outcome::Checked,
            Err(refusal) => format!("{refusal}, where PHP gave {php}"),
        };
        self.permits(&difference, context);
        Outcome::Left
    }

    /// `config_get`: the keys PHP's config holds, against this crate's section.
    fn config(&self, key: Option<&Value>, php: &Value) -> Result<(), String> {
        let key = match key {
            None | Some(Value::Null) => "",
            Some(Value::String(key)) => key.strip_prefix("hashids").unwrap_or(key),
            Some(other) => panic!("a config key: {other}"),
        };
        let Some(value) = php.get("ok") else {
            return Err(format!("PHP threw reading `{key}`: {}", php["throws"]));
        };
        let parts: Vec<&str> = key
            .trim_start_matches('.')
            .split('.')
            .filter(|part| !part.is_empty())
            .collect();
        match parts.as_slice() {
            [] => {
                self.default_matches(&value["default"])?;
                self.connections_match(&value["connections"])
            }
            ["default"] => self.default_matches(value),
            ["connections"] => self.connections_match(value),
            ["connections", name] => self.connection_matches(name, value),
            ["connections", name, field] => {
                let options = self.section.options(name)?;
                match *field {
                    "salt" => (*value == Value::String(options.salt.clone()))
                        .then_some(())
                        .ok_or_else(|| format!("the salt is `{}` where PHP's is {value}", options.salt)),
                    "length" => (value.as_u64() == Some(u64::try_from(options.min_length).unwrap()))
                        .then_some(())
                        .ok_or_else(|| {
                            format!("the length is {} where PHP's is {value}", options.min_length)
                        }),
                    "alphabet" => (*value == Value::String(options.alphabet.clone()))
                        .then_some(())
                        .ok_or_else(|| format!("the alphabet differs from PHP's {value}")),
                    // A `driver` key: this crate has no drivers.
                    _ => Ok(()),
                }
            }
            _ => Err(format!("`{key}` isn't a key this crate's config has")),
        }
    }

    fn default_matches(&self, php: &Value) -> Result<(), String> {
        match &self.section.default {
            Ok(default) if *php == Value::String(default.clone()) => Ok(()),
            Ok(default) => Err(format!(
                "the default connection is `{default}` where PHP's is {php}"
            )),
            Err(why) => Err(why.clone()),
        }
    }

    /// PHP's connection names and settings. The `alternative` connection PHP ships, whose example
    /// values throw on first use, is left out here: `laravel-hashids.config.connections.alternative`.
    fn connections_match(&self, php: &Value) -> Result<(), String> {
        let Value::Object(connections) = php else {
            return Err(format!("PHP's connections are {php}"));
        };
        for (name, value) in connections {
            if name == "alternative" && !self.section.connections.contains_key(name) {
                assert!(
                    value["salt"] == "your-salt-string" && value["length"] == "your-length-integer",
                    "PHP's `alternative` connection changed: {value}"
                );
                continue;
            }
            self.connection_matches(name, value)?;
        }
        for name in self.section.connections.keys() {
            if !connections.contains_key(name) {
                return Err(format!(
                    "this crate configures `{name}`, which PHP's config lacks"
                ));
            }
        }
        Ok(())
    }

    /// The keys PHP's config holds for a connection; a missing key takes its default.
    fn connection_matches(&self, name: &str, php: &Value) -> Result<(), String> {
        let options = self.section.options(name)?;
        for field in ["salt", "length", "alphabet"] {
            if let Some(php_value) = php.get(field) {
                let ours = match field {
                    "salt" => Value::String(options.salt.clone()),
                    "length" => json!(options.min_length),
                    _ => Value::String(options.alphabet.clone()),
                };
                if *php_value != ours {
                    return Err(format!(
                        "connection `{name}`: {field} is {ours} where PHP's is {php_value}"
                    ));
                }
            }
        }
        Ok(())
    }

    /// The identity two steps' results share, for PHP's `===`.
    fn identity(&self, value: &Value) -> Option<String> {
        let handle = match value {
            Value::Object(reference) if reference.contains_key("$step") => {
                let created = usize::try_from(reference["$step"].as_u64().expect("$step")).unwrap();
                (1..self.created.len()).find(|handle| self.created[*handle] == created)?
            }
            Value::Object(reference) => reference["handle"].as_str()?[1..].parse().ok()?,
            _ => return None,
        };
        Some(match self.handles.get(handle)?.as_ref()? {
            Handle::Manager => "manager".to_owned(),
            Handle::Second(_) => format!("second:{handle}"),
            Handle::Connection(name) => format!("connection:{name}"),
            Handle::Built(_) => format!("built:{handle}"),
            Handle::Config => "config".to_owned(),
        })
    }

    /// A connection by name: the name it resolved to. `manager` is the second manager of
    /// `manager_make_connection`; otherwise it's the application's.
    async fn connection(
        &mut self,
        name: String,
        manager: Option<HashidsManager>,
        application: Option<&Application>,
    ) -> Result<String, Refusal> {
        let built = self.built(application).await;
        let resolved = |default: &str| {
            if name.is_empty() {
                default.to_owned()
            } else {
                name.clone()
            }
        };
        match manager {
            Some(manager) => manager
                .connection(&name)
                .map(|_| resolved(manager.default_name()))
                .map_err(Refusal::from),
            None => built.connection(&name).map(|_| resolved(&built.default_name())),
        }
    }

    /// `provider_resolve`: what the container gives, as the handle it stands for.
    async fn resolve(&mut self, binding: &str, application: Option<&Application>) -> Result<Handle, Refusal> {
        let built = self.built(application).await;
        let refusal = || built.refusal().expect("the manager wasn't built");
        match binding {
            "hashids" | "Vinkla\\Hashids\\HashidsManager" => {
                if !matches!(built, Built::Manager(_)) {
                    return Err(refusal());
                }
                let application = application.expect("a provider step needs an application");
                let first: Arc<HashidsManager> = application.resolve::<HashidsManager>().await.into();
                let second: Arc<HashidsManager> = application.resolve::<HashidsManager>().await.into();
                assert!(Arc::ptr_eq(&first, &second), "the manager is a singleton");
                Ok(Handle::Manager)
            }
            "hashids.connection" | "Hashids\\Hashids" => {
                let Built::Manager(manager) = &built else {
                    return Err(refusal());
                };
                let application = application.expect("a provider step needs an application");
                let hashids = application.resolve::<Hashids>().await;
                assert_eq!(hashids.min_length(), manager.default_connection().min_length());
                assert_eq!(hashids.encode_one(1), manager.default_connection().encode_one(1));
                Ok(Handle::Connection(manager.default_name().to_owned()))
            }
            _ => unreachable!("a container binding: {binding}"),
        }
    }

    async fn step(
        &mut self,
        step: usize,
        application: Option<&Application>,
        diverged: &BTreeSet<String>,
    ) -> Outcome {
        self.step = step;
        let current = self.steps[step].clone();
        let call = current["call"].as_str().expect("a call").to_owned();
        let args: Vec<Value> = current["args"].as_array().cloned().unwrap_or_default();
        let php = current["php"].clone();
        let context = self.context(step);
        let target = self.target(&current["target"]);
        // A step works with what an earlier step returned.
        if matches!(
            call.as_str(),
            "inspect" | "encode" | "handle_class" | "manager_create_connection" | "manager_make_connection"
        ) && target.is_none_or(|target| self.handles[target].is_none())
        {
            return self.leave(&call, &args, &php, diverged, &context);
        }
        let target = target.unwrap_or(1);

        match call.as_str() {
            "config_get" => match self.config(args.first(), &php) {
                Ok(()) => Outcome::Checked,
                Err(difference) => {
                    self.permits(&difference, &context);
                    Outcome::Left
                }
            },
            "manager_default_get" => {
                let ours = self
                    .section
                    .default
                    .clone()
                    .map(|default| Some(Value::String(default)))
                    .map_err(Refusal::Unrepresentable);
                self.judge(ours, &php, &context)
            }
            "manager_connection" | "manager_make_connection" => {
                let manager = match self.handles[target].as_ref() {
                    Some(Handle::Second(manager)) if call == "manager_make_connection" => {
                        Some(manager.clone())
                    }
                    _ => None,
                };
                let ours = self
                    .connection(connection_name(args.first()), manager, application)
                    .await;
                self.created(step, ours.clone().ok().map(Handle::Connection));
                self.judge(ours.map(|_| None), &php, &context)
            }
            "manager_connection_config" => {
                let name = match connection_name(args.first()) {
                    name if name.is_empty() => self.section.default.clone().unwrap_or_default(),
                    name => name,
                };
                let ours = self.section.options(&name);
                let same = ours.as_ref().is_ok_and(|options| {
                    php["ok"]["salt"] == Value::String(options.salt.clone())
                        && php["ok"]["length"] == json!(options.min_length)
                });
                if same {
                    return Outcome::Checked;
                }
                let ours = ours.map(|options| {
                    Some(json!({
                        "salt": options.salt,
                        "length": options.min_length,
                    }))
                });
                let ours = ours.map_err(|why| {
                    if why.starts_with("this crate configures no connection") {
                        Refusal::NotConfigured(name.clone())
                    } else {
                        Refusal::Unrepresentable(why)
                    }
                });
                self.judge(ours, &php, &context)
            }
            "manager_connections" => {
                if let Built::Manager(manager) = self.built(application).await {
                    for name in php["ok"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        assert!(
                            manager.connection(name).is_ok(),
                            "{context}: PHP built `{name}`, which this crate doesn't configure"
                        );
                    }
                }
                self.leave(&call, &args, &php, diverged, &context)
            }
            "inspect" => {
                let ours = match self.handles[target].as_ref().expect("a handle") {
                    Handle::Connection(name) => self.section.options(name).ok(),
                    Handle::Built(options) => Some(options.clone()),
                    _ => None,
                };
                let same = ours.is_some_and(|options| {
                    php["ok"]["class"] == "Hashids\\Hashids"
                        && php["ok"]["salt"] == Value::String(options.salt)
                        && php["ok"]["min_hash_length"] == json!(options.min_length)
                });
                if same {
                    Outcome::Checked
                } else {
                    self.permits(
                        &format!("the connection differs from PHP's {}", php["ok"]),
                        &context,
                    );
                    Outcome::Left
                }
            }
            "encode" => {
                let ours = match self.handles[target].as_ref().expect("a handle") {
                    Handle::Connection(name) => {
                        let name = name.clone();
                        self.built(application).await.connection(&name)
                    }
                    Handle::Built(options) => options.build().map_err(Refusal::Invalid),
                    other => panic!("{context}: encoding needs a connection, not {other:?}"),
                };
                let ours = ours.and_then(|hashids| match numbers(&args) {
                    Ok(numbers) => hashids
                        .encode(&numbers)
                        .map(Value::String)
                        .map_err(|why| Refusal::Core(why.to_string())),
                    Err(why) => Err(Refusal::Core(why)),
                });
                self.judge(ours.map(Some), &php, &context)
            }
            "same" => {
                let first = self.identity(&argument(&self.steps, &args[0]));
                let second = self.identity(&argument(&self.steps, &args[1]));
                match (first, second) {
                    (Some(first), Some(second)) => {
                        self.judge(Ok(Some(Value::Bool(first == second))), &php, &context)
                    }
                    _ => self.leave(&call, &args, &php, diverged, &context),
                }
            }
            // PHP's factory: `Options::build` stands in for it, and no handle does.
            "provider_resolve"
                if args[0]
                    .as_str()
                    .is_some_and(|binding| binding == "hashids.factory" || binding.ends_with("Factory")) =>
            {
                self.created(step, None);
                self.leave(&call, &args, &php, diverged, &context)
            }
            "provider_resolve" => {
                let ours = self
                    .resolve(args[0].as_str().expect("a container binding"), application)
                    .await;
                self.created(step, ours.clone().ok());
                self.judge(ours.map(|_| None), &php, &context)
            }
            "handle_class" => {
                let class = php["ok"].as_str().unwrap_or("");
                let ours = match (self.handles[target].as_ref().expect("a handle"), class) {
                    (Handle::Manager, "Vinkla\\Hashids\\HashidsManager") => {
                        assert!(std::any::type_name::<HashidsManager>().ends_with("HashidsManager"));
                        Ok(None)
                    }
                    // PHP's probe subclass stands for a second manager of this crate's kind.
                    (Handle::Second(_), "Vinkla\\Hashids\\HashidsManager" | "Conformance\\ProbeManager") => {
                        Ok(None)
                    }
                    (Handle::Connection(_) | Handle::Built(_), "Hashids\\Hashids") => {
                        assert!(std::any::type_name::<Hashids>().ends_with("::Hashids"));
                        Ok(None)
                    }
                    _ => return self.leave(&call, &args, &php, diverged, &context),
                };
                self.judge(ours, &php, &context)
            }
            "manager_new" => {
                let ours = match self.built(application).await {
                    Built::Manager(manager) => Ok(manager),
                    other => Err(other.refusal().expect("a refusal")),
                };
                self.created(
                    step,
                    ours.as_ref().ok().map(|manager| Handle::Second(manager.clone())),
                );
                self.judge(ours.map(|_| None), &php, &context)
            }
            "factory_make" | "manager_create_connection" => {
                let ours = settings(&args[0])
                    .map_err(Refusal::Unrepresentable)
                    .and_then(|options| options.build().map(|_| options).map_err(Refusal::Invalid));
                self.created(
                    step,
                    ours.as_ref().ok().map(|options| Handle::Built(options.clone())),
                );
                self.judge(ours.map(|_| None), &php, &context)
            }
            "manager_call" => {
                let method = args[0].as_str().expect("a method").to_owned();
                if method == "connection" {
                    let ours = self
                        .connection(connection_name(args.get(1)), None, application)
                        .await;
                    self.created(step, ours.clone().ok().map(Handle::Connection));
                    return self.judge(ours.map(|_| None), &php, &context);
                }
                let built = self.built(application).await;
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
                self.judge(ours.map(Some), &php, &context)
            }
            "manager_config" => {
                self.created(step, Some(Handle::Config));
                self.judge(Ok(None), &php, &context)
            }
            "facade_call" => {
                let method = args[0].as_str().expect("a method").to_owned();
                if !matches!(
                    method.as_str(),
                    "encode" | "decode" | "encodeHex" | "decodeHex" | "connection"
                ) {
                    return self.leave(&call, &args, &php, diverged, &context);
                }
                let rest: Vec<Value> = args[1..]
                    .iter()
                    .map(|value| argument(&self.steps, value))
                    .collect();
                let built = self.built(application).await;
                let name = if method == "connection" {
                    connection_name(rest.first())
                } else {
                    String::new()
                };
                let (ours, handle) = match built.refusal() {
                    Some(refusal) => (Err(refusal), None),
                    None => {
                        let application = application.expect("a facade step needs an application");
                        match application
                            .scope(async || facade_call(&method, &rest).await)
                            .await
                        {
                            Ok(Facade::Value(value)) => (Ok(Some(value)), None),
                            Ok(Facade::Connection(returned)) => {
                                let name = if name.is_empty() {
                                    built.default_name()
                                } else {
                                    name
                                };
                                // What the facade gave is the manager's connection.
                                let connection = built.connection(&name).expect("the connection");
                                assert_eq!(returned.encode_one(1), connection.encode_one(1));
                                (Ok(None), Some(Handle::Connection(name)))
                            }
                            Err(error) => (Err(Refusal::Facade(error.to_string())), None),
                        }
                    }
                };
                if method == "connection" {
                    self.created(step, handle);
                }
                self.judge(ours, &php, &context)
            }
            _ => self.leave(&call, &args, &php, diverged, &context),
        }
    }
}

async fn run(group: &str) {
    let diverged = diverged_abilities();
    let (mut checked, mut left) = (0, 0);
    for case in cases(group) {
        let section = Section::from_app_config(case.get("app_config"));
        let application = section.port_config().map(application);
        let id = case["id"].as_str().expect("a case id").to_owned();
        let ability = case["ability"].as_str().expect("an ability").to_owned();
        // A listed divergence belongs to a `diverged` ability: the case's own, or one that documents it.
        if DIVERGENCE_STEPS
            .iter()
            .any(|(listed_group, listed_id, _)| *listed_group == group && *listed_id == id)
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
        let mut case = Case {
            group: group.to_owned(),
            id,
            ability,
            steps: case["steps"].as_array().expect("steps").clone(),
            section,
            handles: vec![None, Some(Handle::Manager)],
            created: vec![usize::MAX, usize::MAX],
            built: None,
            step: 0,
            diverged: 0,
        };
        for step in 0..case.steps.len() {
            match case.step(step, application.as_ref(), &diverged).await {
                Outcome::Checked => checked += 1,
                Outcome::Left => left += 1,
            }
        }
    }

    // A listed step that matched PHP is a stale entry.
    let mut seen = SEEN_DIVERGENCES.with(|seen| std::mem::take(&mut *seen.borrow_mut()));
    for &(_, listed_id, listed_step) in DIVERGENCE_STEPS.iter().filter(|(listed, ..)| *listed == group) {
        assert!(
            seen.remove(&(group.to_owned(), listed_id.to_owned(), listed_step)),
            "{group}/{listed_id} step {listed_step} matched PHP: remove it from DIVERGENCE_STEPS"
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
