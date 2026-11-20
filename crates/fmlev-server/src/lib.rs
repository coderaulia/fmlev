use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::info;

use fmlev_mem::{find_fm_process, find_module_bases};

pub mod ui_bundle;
pub use ui_bundle::embedded_ui_html;
pub const DEFAULT_OFFSETS_JSON: &str = include_str!("../../../offsets/v26.0.0.json");

pub mod routes;
pub mod state;

#[cfg(test)]
mod tests;

pub use routes::*;
pub use state::*;

pub async fn start_server(port: u16) -> anyhow::Result<()> {
    let (listener, app, _) = bind_server(port).await?;
    serve_bound(listener, app).await
}

/// Binds before returning so callers can distinguish successful startup from a port conflict.
pub async fn bind_server(port: u16) -> anyhow::Result<(tokio::net::TcpListener, axum::Router, ServerState)> {
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    info!("Starting fmlev Live Editor Server at http://{}", listener.local_addr()?);
    let state = ServerState::from_inner(Arc::new(RwLock::new(AppState::default())));

    // Try auto-attaching on startup in background
    let initial_state = state.clone();
    tokio::spawn(async move {
        if let Ok(proc) = find_fm_process() {
            let pid = proc.pid;
            let bases = find_module_bases(pid).unwrap_or(fmlev_mem::ModuleBases {
                game_assembly_base: None,
                unity_player_base: None,
                fm_exe_base: None,
                game_plugin_base: None,
            });
            let mut w = initial_state.inner.write().await;
            w.pid = Some(pid);
            w.exe_path = Some(proc.exe_path.to_string_lossy().to_string());
            w.is_proton = proc.is_proton;
            w.wine_prefix = proc.wine_prefix.map(|p| p.to_string_lossy().to_string());
            w.game_assembly_base = bases.game_assembly_base;
            w.unity_player_base = bases.unity_player_base;
            w.fm_exe_base = bases.fm_exe_base;
            w.is_attached = true;
            let _ = w.context_mgr.try_attach();
            let driver = routes::search::live_driver(&w.context_mgr);
            drop(w);
            routes::search::ensure_index(&initial_state, driver);
            info!("Auto-attached to FM26 process (PID: {}) on server start", pid);
        }
    });

    Ok((listener, create_router(state.clone()), state))
}

pub async fn serve_bound(listener: tokio::net::TcpListener, app: axum::Router) -> anyhow::Result<()> {
    axum::serve(listener, app).await?;
    Ok(())
}

pub async fn wait_for_overlay(state: &ServerState, timeout: std::time::Duration) -> anyhow::Result<()> {
    tokio::time::timeout(timeout, async {
        let mut polls = tokio::time::interval(std::time::Duration::from_millis(250));
        loop {
            polls.tick().await;
            if overlay_ready(state).await {
                return;
            }
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("FM26 is not attached with GameAssembly loaded. Start or attach to FM26 and retry"))
}

pub(crate) async fn overlay_ready(state: &ServerState) -> bool {
    let app = state.inner.read().await;
    app.is_attached
        && app.game_assembly_base.is_some()
        && app.context_mgr.session.as_ref().is_some_and(|session| {
            Some(session.driver.pid()) == app.pid && session.bases.game_assembly_base == app.game_assembly_base
        })
}
