use std::sync::Arc;

use axum::{Router, extract::State};
use collect_metadata::Collector;

#[path = "batches.rs"]
mod batches;
#[path = "emby.rs"]
mod emby;
#[path = "errors.rs"]
mod errors;
#[path = "metadata.rs"]
mod metadata;
#[path = "settings.rs"]
mod settings;

type AppState = State<Arc<Collector>>;

pub(crate) fn routes() -> Router<Arc<Collector>> {
    Router::new()
        .merge(settings::routes())
        .merge(emby::routes())
        .merge(metadata::routes())
        .merge(batches::routes())
}

pub(crate) use errors::api_diagnostics;
