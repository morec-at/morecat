use firestore::{FirestoreDb, FirestoreDbOptions};
use morecat_read_model_updater::http::{FirestoreConfig, router};
use sqlx::PgPool;
use std::env::{self, VarError};
use std::process::ExitCode;
use tokio::net::TcpListener;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    tracing::subscriber::set_global_default(morecat_read_model_updater::log_subscriber(
        std::io::stderr,
    ))?;
    let config = FirestoreConfig::from_env()?;
    let port = match env::var("PORT") {
        Ok(value) => value.parse::<u16>()?,
        Err(VarError::NotPresent) => 8080,
        Err(error) => return Err(error.into()),
    };
    let options = FirestoreDbOptions::new(config.project_id).with_database_id(config.database_id);
    let db = FirestoreDb::with_options(options).await?;
    let pool = PgPool::connect_lazy(&env::var("DATABASE_URL")?)?;
    let listener = TcpListener::bind(("0.0.0.0", port)).await?;
    axum::serve(listener, router(db, pool)).await?;
    Ok(())
}
