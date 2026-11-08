use axum::{extract::State, http::StatusCode, response::{IntoResponse, Response}, Json};
use serde::Deserialize;

use fmlev_core::native_promise::ExtendPromise;
use fmlev_core::search_index::GameDay;

use super::{api_error, core_status};
use crate::state::ServerState;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadPromises {
    player_id: i32,
}

pub async fn read(State(state): State<ServerState>, Json(req): Json<ReadPromises>) -> Response {
    if req.player_id <= 0 {
        return api_error(StatusCode::BAD_REQUEST, "A positive player ID is required").into_response();
    }
    super::search::warm(&state, &[super::search::Warm::Player(req.player_id)]).await;
    let scope = match state.inner.write().await.context_mgr.player_promise_scope(req.player_id) {
        Ok(scope) => scope,
        Err(error) => return api_error(core_status(&error), error).into_response(),
    };
    match tokio::task::spawn_blocking(move || scope.read()).await {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => api_error(core_status(&error), error).into_response(),
        Err(error) => api_error(StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

pub async fn extend(State(state): State<ServerState>, Json(req): Json<ExtendPromise>) -> Response {
    if req.player_id <= 0 || req.player_uid == 0 || GameDay::new(req.end.year, req.end.day).is_none() {
        return api_error(StatusCode::BAD_REQUEST, "A player identity and a valid deadline are required").into_response();
    }
    super::search::warm(&state, &[super::search::Warm::Player(req.player_id)]).await;
    let mut state = state.inner.write().await;
    match state.context_mgr.player_promise_scope(req.player_id).and_then(|scope| scope.extend(&req)) {
        Ok(value) => Json(value).into_response(),
        Err(error) => api_error(core_status(&error), error).into_response(),
    }
}
