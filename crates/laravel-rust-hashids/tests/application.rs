//! The provider, the facade functions and the services in a consuming Laravel application.
//!
//! The hashes are PHP's, from `conformance/fixtures/cases`: `1` is `jR` and `[1, 2, 3]` is `o2fXhV`
//! with the default connection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use laravel::container::Inject;
use laravel::routing::Params;
use laravel::testing::prelude::*;
use laravel_rust_hashids::{Hashids, HashidsConfig, HashidsManager, HashidsServiceProvider, Options};

/// A handler with the default connection and the manager injected.
async fn invoice(
    Params(hash): Params<String>,
    hashids: Inject<Hashids>,
    manager: Inject<HashidsManager>,
) -> laravel::Result<String> {
    let number = hashids
        .decode_one::<i64>(&hash)
        .map_err(|_| laravel::abort(404))?;
    Ok(manager.connection("invoices")?.encode_one(number)?)
}

/// The facade functions in handlers: a hash is a route parameter.
async fn user(Params(user): Params<String>) -> laravel::Result<String> {
    let id: i64 = laravel_rust_hashids::decode_one(&user).await?;
    Ok(format!("user {id}"))
}

async fn users() -> laravel::Result<String> {
    laravel_rust_hashids::encode(&[1, 2, 3]).await
}

async fn hex(Params(hex): Params<String>) -> laravel::Result<String> {
    laravel_rust_hashids::encode_hex(&hex).await
}

async fn connection(Params(name): Params<String>) -> laravel::Result<String> {
    let hashids = laravel_rust_hashids::connection(&name).await?;
    Ok(hashids.encode_one(1)?)
}

fn application(configure: impl FnOnce(&mut HashidsConfig) + 'static, envs: &[(&str, &str)]) -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(envs.iter().copied())
        .with_providers(|providers| {
            providers.add(HashidsServiceProvider::new());
        })
        .with_config(move |config, _| configure(config.section_mut::<HashidsConfig>()))
        .with_routing(|routing, _| {
            routing.routes(|route| {
                route.get("/user/{user}", user);
                route.get("/users", users);
                route.get("/hex/{hex}", hex);
                route.get("/invoice/{hash}", invoice);
                route.get("/connection/{name}", connection);
            });
        })
        .create()
}

fn invoices(config: &mut HashidsConfig) {
    config.connection("invoices", Options::new().salt("invoice salt").min_length(10));
}

/// `laravel-hashids.provider.register`, `provider.manager` and `provider.connection`.
#[tokio::test]
async fn the_provider_registers_the_manager_and_the_default_connection() {
    let app = application(invoices, &[]);
    app.boot().await.unwrap();

    let first: Arc<HashidsManager> = app.resolve::<HashidsManager>().await.into();
    let second: Arc<HashidsManager> = app.resolve::<HashidsManager>().await.into();
    assert!(Arc::ptr_eq(&first, &second), "the manager is a singleton");

    let connection = app.resolve::<Hashids>().await;
    assert_eq!(connection.encode_one(1).unwrap(), "jR");
    assert_eq!(connection.min_length(), 0);
    assert_eq!(first.default_name(), "main");
    assert_eq!(first.encode_one(1).unwrap(), connection.encode_one(1).unwrap());
    assert_eq!(
        first.connection("invoices").unwrap().min_length(),
        10,
        "a named connection keeps its own settings"
    );
}

/// `laravel-hashids.provider.boot`: a connection with invalid settings stops the application before
/// it serves a request. PHP throws on the first use of that connection.
#[tokio::test]
async fn boot_refuses_an_invalid_connection() {
    let app = application(
        |config| {
            config.connection("bad", Options::new().alphabet("abc"));
        },
        &[],
    );
    let error = app.boot().await.unwrap_err();
    assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        error
            .to_string()
            .contains("hashids connection `bad` is invalid: the alphabet has 3 unique characters"),
        "{error:#}"
    );
}

/// `laravel-hashids.manager.construct` and `laravel-hashids.provider.boot`: the default connection
/// must exist.
#[tokio::test]
async fn boot_refuses_a_default_connection_that_isnt_configured() {
    let app = application(
        |config| {
            config.default = String::from("alerts");
        },
        &[],
    );
    let error = app.boot().await.unwrap_err();
    assert!(
        error
            .to_string()
            .contains("hashids connection `alerts` isn't configured"),
        "{error:#}"
    );
}

/// `laravel-hashids.facade`.
#[tokio::test]
async fn the_facade_encodes_and_decodes_in_a_route() {
    let app = application(|_| {}, &[]);
    app.get("/users").await.assert_ok().assert_see("o2fXhV");
    app.get("/user/jR").await.assert_ok().assert_see("user 1");
}

/// `laravel-hashids.facade`: a hash from a URL is user input, so a bad one is a 404 and never a 500.
#[tokio::test]
async fn a_bad_hash_in_a_route_is_a_404() {
    let app = application(|_| {}, &[]);
    for hash in [
        "",
        "jR1",
        "%20jR",
        "jR%20",
        "nG",
        "o2fXhV",
        "jRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRR",
        "j%0A",
    ] {
        app.get(format!("/user/{hash}"))
            .await
            .assert_status(StatusCode::NOT_FOUND);
    }
}

/// `laravel-hashids.facade` and `laravel-hashids.facade.connection`: hexadecimal, a named connection,
/// an empty name and a name nothing configured.
#[tokio::test]
async fn the_facade_encodes_hex_and_resolves_connections() {
    let app = application(invoices, &[]);
    app.get("/hex/deadbeef").await.assert_ok().assert_see("wpVL4j9g");
    app.get("/hex/nothex")
        .await
        .assert_status(StatusCode::INTERNAL_SERVER_ERROR);

    let invoices = Options::new()
        .salt("invoice salt")
        .min_length(10)
        .build()
        .unwrap()
        .encode_one(1)
        .unwrap();
    app.get("/connection/invoices")
        .await
        .assert_ok()
        .assert_see(invoices.as_str());
    app.get("/connection/main").await.assert_ok().assert_see("jR");
    app.scope(async || {
        // An empty name is the default connection.
        let empty = laravel_rust_hashids::connection("").await.unwrap();
        let default = laravel_rust_hashids::default_connection().await.unwrap();
        assert_eq!(empty.encode_one(1).unwrap(), "jR");
        assert_eq!(default.encode_one(1).unwrap(), "jR");
    })
    .await;
    app.get("/connection/nope")
        .await
        .assert_status(StatusCode::INTERNAL_SERVER_ERROR);
}

/// `laravel-hashids.provider.manager` and `provider.connection`: a handler takes the services with
/// `Inject`. `laravel-hashids.facade.manager-methods`: the manager's own methods are reached that way.
#[tokio::test]
async fn handlers_inject_the_manager_and_the_default_connection() {
    let app = application(invoices, &[]);
    let invoice = Options::new()
        .salt("invoice salt")
        .min_length(10)
        .build()
        .unwrap()
        .encode_one(1)
        .unwrap();
    app.get("/invoice/jR")
        .await
        .assert_ok()
        .assert_see(invoice.as_str());
    app.get("/invoice/nope")
        .await
        .assert_status(StatusCode::NOT_FOUND);
    app.scope(async || {
        let manager = laravel::resolve::<HashidsManager>().await.unwrap();
        assert_eq!(manager.default_name(), "main");
        assert_eq!(
            manager.connection_names().collect::<Vec<_>>(),
            ["invoices", "main"]
        );
    })
    .await;
}

/// `laravel-hashids.config.connection.salt` and `.length` through the environment.
#[tokio::test]
async fn the_environment_configures_the_default_and_main() {
    let app = application(
        |_| {},
        &[
            ("HASHIDS_CONNECTION", "main"),
            ("HASHIDS_SALT", "my salt"),
            ("HASHIDS_LENGTH", "8"),
        ],
    );
    app.boot().await.unwrap();
    let expected = Options::new()
        .salt("my salt")
        .min_length(8)
        .build()
        .unwrap()
        .encode_one(1)
        .unwrap();
    assert_eq!(expected.len(), 8);
    app.get("/user/jR").await.assert_status(StatusCode::NOT_FOUND);
    app.get(format!("/user/{expected}"))
        .await
        .assert_ok()
        .assert_see("user 1");
}

/// `laravel-hashids.config.connection.length`: a variable that doesn't parse stops the application and
/// is named.
#[test]
#[should_panic(expected = "`HASHIDS_LENGTH` is set to `many`")]
fn an_invalid_environment_variable_stops_the_application() {
    let _app = application(|_| {}, &[("HASHIDS_LENGTH", "many")]);
}

/// A `HASHIDS_*` variable of bytes that aren't valid UTF-8 can't be read as text, and the
/// application's `Env` leaves it out: a salt would fall back to none, and every id would encode
/// unsalted. Boot stops instead, and the error names the variable, not its bytes. Only a child
/// process can be given such a variable.
#[cfg(unix)]
#[test]
fn a_salt_that_isnt_utf8_stops_the_application() {
    use std::os::unix::ffi::OsStringExt;

    let salt = std::ffi::OsString::from_vec(vec![0xff, 0xfe, 0xfd]);
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "boot_in_a_process_with_a_salt_that_isnt_utf8",
            "--nocapture",
        ])
        .env("HASHIDS_SALT", salt)
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "the application booted without its salt"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("`HASHIDS_SALT` is set to bytes that aren't valid UTF-8"),
        "{stderr}"
    );
}

/// Run by `a_salt_that_isnt_utf8_stops_the_application`, in the child process it starts. Anywhere
/// else there is no such salt, and it does nothing.
#[cfg(unix)]
#[tokio::test]
async fn boot_in_a_process_with_a_salt_that_isnt_utf8() {
    let unreadable = std::env::var_os("HASHIDS_SALT").is_some_and(|salt| salt.to_str().is_none());
    if !unreadable {
        return;
    }
    let error = match application(|_| {}, &[]).boot().await {
        Ok(()) => panic!("the application booted without its salt"),
        Err(error) => error,
    };
    panic!("{error}");
}

/// `laravel-hashids.config.default`, `manager.default-get` and `facade.connection`: the default
/// connection is the one its name says, and it keeps its own salt and length.
#[tokio::test]
async fn the_default_connection_is_the_one_its_name_says() {
    let app = application(
        |config| {
            config.default = String::from("alerts");
            config
                .connection("alerts", Options::new().salt("alerts salt").min_length(12))
                .connection("main", Options::new().salt("another salt"));
        },
        &[],
    );
    app.boot().await.unwrap();
    let alerts = Options::new()
        .salt("alerts salt")
        .min_length(12)
        .build()
        .unwrap()
        .encode_one(5)
        .unwrap();
    let main = Options::new()
        .salt("another salt")
        .build()
        .unwrap()
        .encode_one(5)
        .unwrap();
    assert_eq!(alerts.len(), 12);
    assert_ne!(alerts, main);
    app.scope(async || {
        let manager = laravel::resolve::<HashidsManager>().await.unwrap();
        assert_eq!(manager.default_name(), "alerts");
        assert_eq!(manager.encode_one(5).unwrap(), alerts);
        let default = laravel_rust_hashids::default_connection().await.unwrap();
        assert_eq!(default.min_length(), 12);
        assert_eq!(laravel_rust_hashids::encode_one(5).await.unwrap(), alerts);
        let named = laravel_rust_hashids::connection("main").await.unwrap();
        assert_eq!(named.min_length(), 0);
        assert_eq!(named.encode_one(5).unwrap(), main);
    })
    .await;
}

/// A hash check isn't authentication. This is PHP's own case
/// `decode/wrong-salt-decodes-to-other-numbers`, through the facade: a hash made with another salt
/// passes the checks and decodes to another id.
#[tokio::test]
async fn a_hash_of_another_connection_can_decode_to_another_id() {
    let app = application(
        |config| {
            config.default = String::from("with-b");
            config
                .connection("with-a", Options::new().salt("a"))
                .connection("with-b", Options::new().salt("b"))
                .connection("main", Options::new());
        },
        &[],
    );
    app.scope(async || {
        let hash = laravel_rust_hashids::connection("with-a")
            .await
            .unwrap()
            .encode_one(138)
            .unwrap();
        assert_eq!(hash, "lVB");
        assert_eq!(laravel_rust_hashids::decode_one::<u64>(&hash).await.unwrap(), 531);
    })
    .await;
}
