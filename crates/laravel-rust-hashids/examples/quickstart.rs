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
