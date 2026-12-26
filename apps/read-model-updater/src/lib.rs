pub mod draft;
pub mod eventarc;
pub mod firestore_events;
pub mod http;
pub mod rebuild;

pub fn log_subscriber<W>(writer: W) -> impl tracing::Subscriber + Send + Sync
where
    W: for<'a> tracing_subscriber::fmt::MakeWriter<'a> + Send + Sync + 'static,
{
    use tracing_subscriber::prelude::*;

    let layer = tracing_subscriber::fmt::layer()
        .json()
        .flatten_event(true)
        .with_writer(writer);
    let targets = tracing_subscriber::filter::Targets::new()
        .with_target("morecat_read_model_updater", tracing::Level::ERROR);
    tracing_subscriber::registry().with(targets).with(layer)
}
