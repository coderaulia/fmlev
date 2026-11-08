use axum::{extract::State, http::StatusCode, response::{IntoResponse, Response}, Json};
use serde::Deserialize;

use fmlev_core::{native_loan::LoanEndEdit, search_index::GameDay};

use super::{api_error, core_status};
use crate::state::ServerState;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadLoan {
    player_id: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleLoanReturn {
    player_id: i32,
    player_uid: u32,
    expected: fmlev_core::native_loan::ActiveLoan,
    end: GameDay,
}

async fn loan(state: ServerState, id: i32, edit: Option<LoanEndEdit>) -> Response {
    if id <= 0 {
        return api_error(StatusCode::BAD_REQUEST, "A positive player ID is required").into_response();
    }
    super::search::warm(&state, &[super::search::Warm::Player(id)]).await;
    let mut state = state.inner.write().await;
    match state.context_mgr.player_loan(id, edit) {
        Ok(value) => Json(value).into_response(),
        Err(error) => api_error(core_status(&error), error).into_response(),
    }
}

pub async fn read(State(state): State<ServerState>, Json(req): Json<ReadLoan>) -> Response {
    loan(state, req.player_id, None).await
}

pub async fn schedule_return(State(state): State<ServerState>, Json(req): Json<ScheduleLoanReturn>) -> Response {
    if req.player_uid == 0 || GameDay::new(req.end.year, req.end.day).is_none() {
        return api_error(StatusCode::BAD_REQUEST, "A player UID and a valid loan end date are required").into_response();
    }
    loan(state, req.player_id, Some(LoanEndEdit {
        player_uid: req.player_uid, expected: req.expected, end: req.end,
    })).await
}
