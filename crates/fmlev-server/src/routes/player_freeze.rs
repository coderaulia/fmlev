//! One server-owned morale freeze at a time. A fresh attach cancels the job.
use std::{sync::Arc, time::Duration};

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use fmlev_core::native_player::NativePlayerRecord;
use fmlev_mem::LinuxMemoryDriver;
use serde::{Deserialize, Serialize};

use super::{api_error, core_status, search};
use crate::state::ServerState;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FreezeRequest {
    player_id: i32,
    player_uid: u32,
    morale: u8,
}

pub(crate) struct PlayerFreeze {
    config: FreezeRequest,
    driver: LinuxMemoryDriver,
    record: NativePlayerRecord,
}

pub async fn read(State(state): State<ServerState>) -> impl IntoResponse {
    let job = state.player_freeze.lock().await;
    Json(serde_json::json!({ "active": job.as_ref().map(|job| &job.config) }))
}

pub async fn start(State(state): State<ServerState>, Json(req): Json<FreezeRequest>) -> Response {
    if req.player_id <= 0 || req.player_uid == 0 || !(1..=20).contains(&req.morale) {
        return api_error(
            StatusCode::BAD_REQUEST,
            "A player ID, UID and morale from 1 to 20 are required",
        )
        .into_response();
    }
    search::warm(&state, &[search::Warm::Player(req.player_id)]).await;
    let mut app = state.inner.write().await;
    let mut active = state.player_freeze.lock().await;
    if active.is_some() {
        return api_error(StatusCode::CONFLICT, "Stop the active player freeze first")
            .into_response();
    }
    let (driver, record, uid) = match app.context_mgr.morale_target(req.player_id) {
        Ok(target) => target,
        Err(error) => return api_error(core_status(&error), error).into_response(),
    };
    if uid != req.player_uid {
        return api_error(
            StatusCode::CONFLICT,
            "Player identity changed. Read morale again",
        )
        .into_response();
    }
    if let Err(error) = record.write_morale(&driver, req.morale) {
        return api_error(core_status(&error), error).into_response();
    }
    let job = Arc::new(PlayerFreeze {
        config: req,
        driver,
        record,
    });
    let response = Json(serde_json::json!({ "active": &job.config })).into_response();
    *active = Some(job.clone());
    tokio::spawn(run(state.clone(), job));
    response
}

pub async fn stop(State(state): State<ServerState>) -> impl IntoResponse {
    *state.player_freeze.lock().await = None;
    Json(serde_json::json!({ "active": null }))
}

async fn run(state: ServerState, job: Arc<PlayerFreeze>) {
    loop {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        // Match attach and mutation lock ordering. Stop waits for any in-flight tick.
        let app = state.inner.write().await;
        let mut active = state.player_freeze.lock().await;
        if !active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &job))
        {
            return;
        }
        let attached = app.context_mgr.session.as_ref().is_some_and(|session| {
            session.driver.pid() == job.driver.pid() && session.bases.game_assembly_base.is_some()
        });
        if !attached
            || job
                .record
                .write_morale(&job.driver, job.config.morale)
                .is_err()
        {
            *active = None;
            return;
        }
    }
}
