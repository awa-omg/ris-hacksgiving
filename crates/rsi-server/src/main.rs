use std::net::SocketAddr;
use std::process::ExitCode;

use rsi_server::{AppState, ServerConfig, build_router};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> ExitCode {
    match serve().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("rsi-server: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn serve() -> Result<(), String> {
    let config = ServerConfig::from_env().map_err(|error| error.to_string())?;
    let state = AppState::open(&config).map_err(|error| error.to_string())?;
    let listener = TcpListener::bind(config.bind)
        .await
        .map_err(|error| format!("cannot bind {}: {error}", config.bind))?;
    println!(
        "rsi-server {} listening on {} (model mode: {})",
        env!("CARGO_PKG_VERSION"),
        config.bind,
        config.model.mode.as_str()
    );
    let router = build_router(state, &config);
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
    .map_err(|error| error.to_string())
}
