//! Injuries, fitness and unhappiness. Writes are EXPERIMENTAL until they are checked in FM26.
use axum::{extract::State, http::StatusCode, response::{IntoResponse, Response}, Json};
use serde::Deserialize;

use fmlev_core::context::welfare::apply_squad_welfare;
use fmlev_core::native_welfare::WelfareAction;

use super::{api_error, core_status, search};
use crate::state::ServerState;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadWelfare {
    player_id: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerWelfareEdit {
    player_id: i32,
    player_uid: u32,
    action: WelfareAction,
    #[serde(default)]
    experimental: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SquadWelfareEdit {
    club_id: i32,
    action: WelfareAction,
    #[serde(default)]
    experimental: bool,
}

const OPT_IN: &str = "Healing and removing unhappiness are experimental: send experimental: true";

async fn player(state: ServerState, id: i32, edit: Option<(u32, WelfareAction)>) -> Response {
    if id <= 0 {
        return api_error(StatusCode::BAD_REQUEST, "A positive player ID is required").into_response();
    }
    search::warm(&state, &[search::Warm::Player(id)]).await;
    let result = state.inner.write().await.context_mgr.player_welfare(id, edit);
    match result {
        Ok((uid, changed, welfare)) => Json(serde_json::json!({
            "player_id": id, "player_uid": uid, "changed": changed, "welfare": welfare, "verified": false,
        })).into_response(),
        Err(error) => api_error(core_status(&error), error).into_response(),
    }
}

pub async fn read(State(state): State<ServerState>, Json(req): Json<ReadWelfare>) -> Response {
    player(state, req.player_id, None).await
}

pub async fn update(State(state): State<ServerState>, Json(req): Json<PlayerWelfareEdit>) -> Response {
    if !req.experimental {
        return api_error(StatusCode::NOT_IMPLEMENTED, OPT_IN).into_response();
    }
    player(state, req.player_id, Some((req.player_uid, req.action))).await
}

pub async fn update_squad(State(state): State<ServerState>, Json(req): Json<SquadWelfareEdit>) -> Response {
    if !req.experimental {
        return api_error(StatusCode::NOT_IMPLEMENTED, OPT_IN).into_response();
    }
    if req.club_id <= 0 {
        return api_error(StatusCode::BAD_REQUEST, "A positive club ID is required").into_response();
    }
    search::warm(&state, &[search::Warm::Club(req.club_id)]).await;
    let anchor = state.inner.write().await.context_mgr.club_squad_anchor(req.club_id);
    let (driver, anchor) = match anchor {
        Ok(found) => found,
        Err(error) => return api_error(core_status(&error), error).into_response(),
    };
    let what = match req.action {
        WelfareAction::Heal => "Healed",
        WelfareAction::ClearUnhappiness => "Unhappiness removed",
    };
    match tokio::task::spawn_blocking(move || apply_squad_welfare(&driver, &anchor, req.action)).await {
        Ok(Ok(report)) => Json(serde_json::json!({
            "status": "success", "club_id": req.club_id, "report": report, "verified": false,
            "message": format!("{what}: {} changed, {} already fine, {} skipped", report.changed, report.unchanged, report.skipped),
        })).into_response(),
        Ok(Err(error)) => api_error(core_status(&error), error).into_response(),
        Err(error) => api_error(StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn writes_need_the_opt_in_and_a_known_action() {
        let app = super::super::create_router(ServerState::from_inner(Default::default()));
        for (method, uri, body, expected) in [
            ("PUT", "/api/player/welfare", r#"{"player_id":5,"player_uid":9,"action":"heal"}"#, 501),
            ("POST", "/api/club/welfare", r#"{"club_id":7,"action":"clear_unhappiness"}"#, 501),
            ("POST", "/api/club/welfare", r#"{"club_id":7,"action":"destroy","experimental":true}"#, 422),
            ("POST", "/api/club/welfare", r#"{"club_id":0,"action":"heal","experimental":true}"#, 400),
            ("POST", "/api/player/welfare", r#"{"player_id":0}"#, 400),
            ("POST", "/api/player/welfare", r#"{"player_id":5,"value":1}"#, 422),
        ] {
            let request = Request::builder().method(method).uri(uri).header("content-type", "application/json").body(Body::from(body)).unwrap();
            assert_eq!(app.clone().oneshot(request).await.unwrap().status().as_u16(), expected, "{method} {uri} {body}");
        }
    }
}
