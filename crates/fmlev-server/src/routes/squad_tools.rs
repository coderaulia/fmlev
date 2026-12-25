//! Squad-wide quick tools and the manager "unsackable" flag.
//!
//! Squad tools reuse fields with in-game evidence (morale byte, contract expiry year). The squad is the
//! contract team of an anchor player: the open player when it belongs to the club, else a validated member
//! of the club's first-team squad vector. Unsackable is EXPERIMENTAL (candidate bit, never checked in game).
use axum::{extract::State, http::StatusCode, response::{IntoResponse, Response}, Json};
use serde::Deserialize;

use super::{api_error, core_status};
use crate::state::ServerState;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SquadToolRequest {
    club_id: i32,
    /// "inspire" (morale 20), "destroy" (morale 1) or "renew" (contract expiry + `years`).
    tool: String,
    years: Option<i32>,
    #[serde(default)]
    all_squads: bool,
}

pub async fn club_squad_tool(State(state): State<ServerState>, Json(req): Json<SquadToolRequest>) -> Response {
    if req.club_id <= 0 {
        return api_error(StatusCode::BAD_REQUEST, "A positive club ID is required").into_response();
    }
    let years = match (req.tool.as_str(), req.years) {
        ("inspire" | "destroy", None) => 0,
        ("inspire" | "destroy", Some(_)) => return api_error(StatusCode::BAD_REQUEST, "years applies to the renew tool only").into_response(),
        ("renew", Some(years)) if (1..=10).contains(&years) => years,
        ("renew", _) => return api_error(StatusCode::BAD_REQUEST, "renew needs years between 1 and 10").into_response(),
        _ => return api_error(StatusCode::BAD_REQUEST, "tool must be inspire, destroy or renew").into_response(),
    };
    super::search::warm(&state, &[super::search::Warm::Club(req.club_id)]).await;
    let tool = req.tool.clone();
    let result = if req.all_squads {
        let session = state.inner.clone().write_owned().await;
        tokio::task::spawn_blocking(move || {
            session.context_mgr.apply_all_club_squads(req.club_id, &tool, years)
        }).await
    } else {
        let (driver, anchor) = {
            let mut writes = state.inner.write().await;
            match writes.context_mgr.club_squad_anchor(req.club_id) {
                Ok(found) => found,
                Err(error) => return api_error(core_status(&error), error).into_response(),
            }
        };
        tokio::task::spawn_blocking(move || match tool.as_str() {
            "inspire" => anchor.set_squad_morale(&driver, fmlev_core::native_player::MORALE_MAX),
            "destroy" => anchor.set_squad_morale(&driver, 1),
            _ => anchor.extend_squad_contracts(&driver, years),
        }).await
    };
    match result {
        Ok(Ok(report)) => Json(serde_json::json!({
            "status": "success",
            "club_id": req.club_id,
            "tool": req.tool,
            "report": report,
            "message": format!("{}: {} changed, {} unchanged, {} skipped", req.tool, report.changed, report.unchanged, report.skipped),
        }))
        .into_response(),
        Ok(Err(error)) => api_error(core_status(&error), error).into_response(),
        Err(error) => api_error(StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnsackableRequest {
    enabled: bool,
    #[serde(default)]
    experimental: bool,
}

const UNSACKABLE_NOTE: &str = "Candidate flag (bit 0 of the human manager dword at +0x404). Unverified in game.";

async fn live_driver(state: &ServerState) -> Result<fmlev_mem::LinuxMemoryDriver, Response> {
    let reads = state.inner.read().await;
    reads.context_mgr.session.as_ref().filter(|s| s.bases.game_assembly_base.is_some()).map(|s| s.driver)
        .ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "Attach to FM26 first").into_response())
}

pub async fn read_unsackable(State(state): State<ServerState>) -> Response {
    let driver = match live_driver(&state).await { Ok(driver) => driver, Err(response) => return response };
    match fmlev_core::native_registration::read_unsackable(&driver) {
        Ok(enabled) => Json(serde_json::json!({ "enabled": enabled, "verified": false, "note": UNSACKABLE_NOTE })).into_response(),
        Err(error) => api_error(core_status(&error), error).into_response(),
    }
}

pub async fn update_unsackable(State(state): State<ServerState>, Json(req): Json<UnsackableRequest>) -> Response {
    if !req.experimental {
        return api_error(StatusCode::NOT_IMPLEMENTED, "Unsackable is experimental: send experimental: true").into_response();
    }
    let driver = match live_driver(&state).await { Ok(driver) => driver, Err(response) => return response };
    match fmlev_core::native_registration::set_unsackable(&driver, req.enabled) {
        Ok(enabled) => Json(serde_json::json!({ "status": "success", "enabled": enabled, "verified": false, "note": UNSACKABLE_NOTE })).into_response(),
        Err(error) => api_error(core_status(&error), error).into_response(),
    }
}
