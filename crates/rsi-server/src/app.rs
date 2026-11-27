use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderValue, Method, header};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

use crate::api;
use crate::config::ServerConfig;
use crate::state::AppState;

pub const MAX_BODY_BYTES: usize = 64 * 1024;

pub fn build_router(state: AppState, config: &ServerConfig) -> Router {
    let index = config.web_dir.join("index.html");
    let statics = ServeDir::new(&config.web_dir).fallback(ServeFile::new(index));
    let mut router = Router::new()
        .nest("/api", api::router(state))
        .fallback_service(statics);
    if !config.cors_origins.is_empty() {
        router = router.layer(cors(&config.cors_origins));
    }
    router.layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

fn cors(origins: &[String]) -> CorsLayer {
    let allowed: Vec<HeaderValue> = origins
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(allowed))
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE])
}
