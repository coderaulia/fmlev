use axum::{
    extract::State,
    http::StatusCode,
    response::{Html, IntoResponse},
    Json,
};

use fmlev_core::search_index::EntityKind;
use fmlev_core::{
    ClubAffiliate, GameContextManager, ClubFinances, CompetitionDetails, NationDetails, PlayerAttributes,
};
use fmlev_mem::get_yama_diagnostic;

use crate::state::{
    AffiliateActionRequest, ClubPresetRequest, CompetitionPresetRequest, ContextSelectRequest,
    NationPresetRequest, PlayerPresetRequest, PlayerUpdateRequest, ServerState,
    StatusResponse,
};
use crate::embedded_ui_html;
use super::{api_error, core_status};

pub async fn serve_ui() -> impl IntoResponse {
    Html(embedded_ui_html())
}

pub async fn get_status(State(state): State<ServerState>) -> impl IntoResponse {
    let r = state.inner.read().await;
    let yama = get_yama_diagnostic();

    Json(StatusResponse {
        attached: r.is_attached,
        pid: r.pid,
        exe_path: r.exe_path.clone(),
        is_proton: r.is_proton,
        wine_prefix: r.wine_prefix.clone(),
        game_assembly_base: r.game_assembly_base.map(|b| format!("0x{:x}", b)),
        unity_player_base: r.unity_player_base.map(|b| format!("0x{:x}", b)),
        fm_exe_base: r.fm_exe_base.map(|b| format!("0x{:x}", b)),
        yama_diagnostics: yama,
    })
}

pub async fn get_context(State(state): State<ServerState>) -> impl IntoResponse {
    let mut w = state.inner.write().await;
    let sync_error = w.context_mgr.sync_live_context().err().map(|error| error.to_string());
    let ctx = w.context_mgr.get_context();
    w.is_attached = ctx.attached;
    w.pid = ctx.pid;

    // New players appear while the game runs (youth intake, regens): keep the search index fresh from the same poll.
    if let Some(driver) = super::search::live_driver(&w.context_mgr) {
        let date = if super::search::date_check_due(&state) {
            w.context_mgr.session.as_ref().and_then(fmlev_core::live_dump::read_game_date)
        } else {
            None
        };
        super::search::maintain_index(&state, driver, date, Some(ctx.player.id));
    }

    let nations = w.context_mgr.all_nations();
    let competitions = w.context_mgr.all_competitions();

    Json(serde_json::json!({
        "connected": ctx.attached,
        "sync_error": sync_error,
        "pid": ctx.pid,
        "game_name": "Football Manager 26",
        "screen_state": ctx.active_screen,
        "sync_mode": ctx.sync_mode,
        "is_pinned": ctx.sync_mode == "pinned",
        "player": ctx.player,
        "active_player": ctx.player,
        "player_writable_fields": w.context_mgr.player_writable_fields(),
        "player_native_status": w.context_mgr.player_native_status()
            .map(|(reason, retry_in_seconds)| serde_json::json!({ "reason": reason, "retry_in_seconds": retry_in_seconds })),
        "club": ctx.club,
        "active_club": ctx.club,
        "nation": ctx.nation,
        "active_nation": ctx.nation,
        "competition": ctx.competition,
        "active_competition": ctx.competition,
        "nations": nations,
        "competitions": competitions,
        "live_clubs": w.context_mgr.live_clubs,
        "live_nations": w.context_mgr.live_nations,
        "live_competitions": w.context_mgr.live_competitions
    }))
}

pub async fn discover_players(State(state): State<ServerState>) -> impl IntoResponse {
    // Seed under the lock (quick), full scan on a worker thread without the lock, merge under the lock.
    let seed = state.inner.write().await.context_mgr.player_discovery_seed();
    let (seed, driver) = match seed {
        Ok(seed) => seed,
        Err(error) => return api_error(StatusCode::BAD_REQUEST, error),
    };
    let found = match tokio::task::spawn_blocking(move || GameContextManager::collect_loaded_players(&seed, &driver)).await {
        Ok(Ok(found)) => found,
        Ok(Err(error)) => return api_error(StatusCode::BAD_REQUEST, error),
        Err(error) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, error),
    };
    let count = state.inner.write().await.context_mgr.apply_loaded_players(found);
    (StatusCode::OK, Json(serde_json::json!({
        "status": "success", "count": count,
        "message": format!("Indexed {count} loaded native players. Search by name to edit their verified attributes, positions and feet.")
    })))
}

pub async fn select_context(
    State(state): State<ServerState>,
    Json(payload): Json<ContextSelectRequest>,
) -> impl IntoResponse {
    let mut warm_targets = Vec::new();
    if let Some(id) = payload.player_id { warm_targets.push(super::search::Warm::Player(id)); }
    if let Some(id) = payload.club_id { warm_targets.push(super::search::Warm::Club(id)); }
    if let Some(id) = payload.nation_id { warm_targets.push(super::search::Warm::Nation(id)); }
    if let Some(id) = payload.competition_id { warm_targets.push(super::search::Warm::Competition(id)); }
    super::search::warm(&state, &warm_targets).await;
    let mut w = state.inner.write().await;
    super::search::prepare_selection(&state, &mut w.context_mgr, payload.nation_id, payload.competition_id);
    let targets = [payload.player_id, payload.club_id, payload.nation_id, payload.competition_id]
        .iter().filter(|target| target.is_some()).count();
    if (payload.unpin == Some(true) && targets != 0) || (payload.unpin != Some(true) && targets != 1) {
        return api_error(StatusCode::BAD_REQUEST, "Select exactly one entity, or unpin without an entity");
    }
    if payload.unpin == Some(true) {
        w.context_mgr.set_sync_mode("auto_follow");
    } else {
        if let Some(pid) = payload.player_id {
            w.context_mgr.allow_native_discovery_retry(pid);
            if let Err(error) = w.context_mgr.select_player(pid) {
                super::search::drop_stale(&state, EntityKind::Player, pid);
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            w.context_mgr.set_sync_mode("pinned");
        }
        if let Some(cid) = payload.club_id {
            if let Err(error) = w.context_mgr.select_club(cid) {
                super::search::drop_stale(&state, EntityKind::Club, cid);
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            w.context_mgr.set_sync_mode("pinned");
        }
        if let Some(nid) = payload.nation_id {
            if let Err(error) = w.context_mgr.select_nation(nid) {
                super::search::drop_stale(&state, EntityKind::Nation, nid);
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            w.context_mgr.set_sync_mode("pinned");
        }
        if let Some(comp_id) = payload.competition_id {
            if let Err(error) = w.context_mgr.select_competition(comp_id) {
                super::search::drop_stale(&state, EntityKind::Competition, comp_id);
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            w.context_mgr.set_sync_mode("pinned");
        }
    }

    let ctx = w.context_mgr.get_context();
    (StatusCode::OK, Json(serde_json::json!({
        "status": "success",
        "is_pinned": ctx.sync_mode == "pinned",
        "sync_mode": ctx.sync_mode,
        "player": ctx.player,
        "active_player": ctx.player,
        "club": ctx.club,
        "active_club": ctx.club,
        "nation": ctx.nation,
        "active_nation": ctx.nation,
        "competition": ctx.competition,
        "active_competition": ctx.competition
    })))
}


#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerOpenRequest {}

/// Load the player whose profile FM26 is showing (not the one the editor had selected) and pin it.
pub async fn open_game_player(State(state): State<ServerState>, Json(_): Json<PlayerOpenRequest>) -> impl IntoResponse {
    let id = {
        let mut w = state.inner.write().await;
        if w.context_mgr.session.is_none() {
            return api_error(StatusCode::BAD_REQUEST, "Attach to FM26 first");
        }
        let _ = w.context_mgr.sync_live_context();
        w.context_mgr.game_open_person_id()
    };
    let Some(id) = id else {
        return api_error(StatusCode::NOT_FOUND, "No player profile is open in FM26 (open one in the game, then try again)");
    };
    super::search::warm(&state, &[super::search::Warm::Player(id)]).await;
    let mut w = state.inner.write().await;
    w.context_mgr.allow_native_discovery_retry(id);
    let selected = w.context_mgr.select_player(id);
    if selected.is_err() || !w.context_mgr.selected_player_is_native() {
        return api_error(StatusCode::NOT_FOUND, format!(
            "The profile open in FM26 (id {id}) has no native player record. If it is a staff member or manager, use Staff > Open in game"));
    }
    w.context_mgr.set_sync_mode("pinned");
    let ctx = w.context_mgr.get_context();
    (StatusCode::OK, Json(serde_json::json!({
        "status": "success", "source": "game_screen", "is_pinned": true, "sync_mode": ctx.sync_mode,
        "player": ctx.player, "active_player": ctx.player
    })))
}

pub async fn update_player(
    State(state): State<ServerState>,
    Json(payload): Json<PlayerUpdateRequest>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Player(payload.player.id)]).await;
    let mut w = state.inner.write().await;
    let name = payload.player.name.clone();
    match w.context_mgr.update_player_fields(payload.player, payload.changed_fields.as_deref()) {
        Ok(_) => {
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Player {} updated successfully!", name),
                    "player": ctx.player,
                    "active_player": ctx.player
                })),
            )
        }
        Err(e) => (
            core_status(&e),
            Json(serde_json::json!({ "status": "error", "message": e.to_string() })),
        ),
    }
}

fn boost_player_attributes(attrs: &mut PlayerAttributes, delta: i8) {
    fn b(val: &mut u8, delta: i8) {
        let res = (*val as i16) + (delta as i16);
        *val = res.clamp(1, 20) as u8;
    }
    b(&mut attrs.corners, delta);
    b(&mut attrs.crossing, delta);
    b(&mut attrs.dribbling, delta);
    b(&mut attrs.finishing, delta);
    b(&mut attrs.first_touch, delta);
    b(&mut attrs.free_kicks, delta);
    b(&mut attrs.heading, delta);
    b(&mut attrs.long_shots, delta);
    b(&mut attrs.passing, delta);
    b(&mut attrs.penalty_taking, delta);
    b(&mut attrs.tackling, delta);
    b(&mut attrs.technique, delta);

    b(&mut attrs.aggression, delta);
    b(&mut attrs.anticipation, delta);
    b(&mut attrs.bravery, delta);
    b(&mut attrs.composure, delta);
    b(&mut attrs.concentration, delta);
    b(&mut attrs.decisions, delta);
    b(&mut attrs.determination, delta);
    b(&mut attrs.flair, delta);
    b(&mut attrs.leadership, delta);
    b(&mut attrs.off_the_ball, delta);
    b(&mut attrs.positioning, delta);
    b(&mut attrs.teamwork, delta);
    b(&mut attrs.vision, delta);
    b(&mut attrs.work_rate, delta);

    b(&mut attrs.acceleration, delta);
    b(&mut attrs.agility, delta);
    b(&mut attrs.balance, delta);
    b(&mut attrs.jumping_reach, delta);
    b(&mut attrs.natural_fitness, delta);
    b(&mut attrs.pace, delta);
    b(&mut attrs.stamina, delta);
    b(&mut attrs.strength, delta);

    b(&mut attrs.consistency, delta);
    b(&mut attrs.important_matches, delta);
    b(&mut attrs.ambition, delta);
    b(&mut attrs.loyalty, delta);
    b(&mut attrs.pressure, delta);
    b(&mut attrs.professionalism, delta);
}

pub async fn apply_player_preset(
    State(state): State<ServerState>,
    Json(payload): Json<PlayerPresetRequest>,
) -> impl IntoResponse {
    if let Some(id) = payload.player_id {
        super::search::warm(&state, &[super::search::Warm::Player(id)]).await;
    }
    let mut w = state.inner.write().await;
    if let Some(pid) = payload.player_id {
        if let Err(error) = w.context_mgr.select_player(pid) {
            return api_error(StatusCode::BAD_REQUEST, error);
        }
    }

    match payload.preset.as_str() {
        "boost_all_2" | "boost_attributes_2" => {
            let result = if w.context_mgr.player_writable_fields().is_some() {
                w.context_mgr.apply_quick_action("boost_all_2")
            } else {
                let mut p = w.context_mgr.context.player.clone();
                boost_player_attributes(&mut p.attributes, 2);
                p.current_ability = (p.current_ability as u16 + 10).min(200) as u8;
                w.context_mgr.update_player(p)
            };
            if let Err(error) = result {
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Boosted writable attributes for {} by +2!", ctx.player.name),
                    "player": ctx.player,
                    "active_player": ctx.player
                })),
            )
        }
        "free_release" => {
            if w.context_mgr.is_live_session() {
                return api_error(StatusCode::NOT_IMPLEMENTED, "FM26 only supports editing an existing release clause to a positive amount");
            }
            let mut p = w.context_mgr.context.player.clone();
            p.contract.release_clause = 0;
            if let Err(error) = w.context_mgr.update_player(p) {
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Set {}'s release clause to $0 for free transfer!", ctx.player.name),
                    "player": ctx.player,
                    "active_player": ctx.player
                })),
            )
        }
        other => {
            let action_str = match other {
                "heal" => "heal_player",
                "remove_promises" | "clear_promises" => "remove_promises",
                "morale" => "max_morale",
                "wonderkid" => "wonderkid",
                "goat" => "max_attributes",
                "extend_contract" => "extend_contract",
                act => act,
            };

            match w.context_mgr.apply_quick_action(action_str) {
                Ok(_) => {
                    let ctx = w.context_mgr.get_context();
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "status": "success",
                            "message": format!("Preset '{}' applied successfully to {}!", payload.preset, ctx.player.name),
                            "player": ctx.player,
                            "active_player": ctx.player
                        })),
                    )
                }
                Err(e) => (
                    core_status(&e),
                    Json(serde_json::json!({ "status": "error", "message": e.to_string() })),
                ),
            }
        }
    }
}

pub async fn update_club(
    State(state): State<ServerState>,
    Json(payload): Json<ClubFinances>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Club(payload.club_id)]).await;
    let mut w = state.inner.write().await;
    let name = payload.club_name.clone();
    match w.context_mgr.update_club(payload) {
        Ok(_) => {
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Club {} updated successfully!", name),
                    "club": ctx.club,
                    "active_club": ctx.club
                })),
            )
        }
        Err(e) => (
            core_status(&e),
            Json(serde_json::json!({ "status": "error", "message": e.to_string() })),
        ),
    }
}

pub async fn apply_club_preset(
    State(state): State<ServerState>,
    Json(payload): Json<ClubPresetRequest>,
) -> impl IntoResponse {
    if let Some(id) = payload.club_id {
        super::search::warm(&state, &[super::search::Warm::Club(id)]).await;
    }
    let mut w = state.inner.write().await;
    if let Some(cid) = payload.club_id {
        if let Err(error) = w.context_mgr.select_club(cid) {
            return api_error(StatusCode::BAD_REQUEST, error);
        }
    }

    match payload.preset.as_str() {
        "morale_squad" if w.context_mgr.session.is_some() => {
            // Native squad morale: anchor on the open player, then find teammates and write
            // with no lock held (the teammate search scans process memory).
            let club_id = w.context_mgr.context.club.club_id;
            let club_name = w.context_mgr.context.club.club_name.clone();
            let (driver, anchor) = match w.context_mgr.live_squad_anchor(club_id) {
                Ok(found) => found,
                Err(error) => return api_error(core_status(&error), error),
            };
            drop(w);
            let result = tokio::task::spawn_blocking(move || anchor.max_squad_morale(&driver)).await;
            match result {
                Ok(Ok(report)) => (
                    StatusCode::OK,
                    Json(serde_json::json!({
                        "status": "success",
                        "message": format!("Squad morale set to 20/20 for {}: {} changed, {} already max, {} skipped (unreadable morale).",
                            club_name, report.changed, report.unchanged, report.skipped),
                        "report": report,
                    })),
                ),
                Ok(Err(error)) => api_error(core_status(&error), error),
                Err(error) => api_error(StatusCode::INTERNAL_SERVER_ERROR, error),
            }
        }
        "morale_squad" => {
            let target_club_id = w.context_mgr.context.club.club_id;
            w.context_mgr.context.player.morale = 100;
            w.context_mgr.context.player.morale_label = "Superb".to_string();
            w.context_mgr.context.player.contract.happiness = "Delighted".to_string();

            for player in w.context_mgr.player_registry.values_mut() {
                if target_club_id == 0 || player.club_id == target_club_id {
                    player.morale = 100;
                    player.morale_label = "Superb".to_string();
                    player.contract.happiness = "Delighted".to_string();
                }
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Maximized squad morale to 100 (Superb) for {}!", ctx.club.club_name),
                    "club": ctx.club,
                    "active_club": ctx.club
                })),
            )
        }
        "clear_bans" => {
            if w.context_mgr.session.is_some() {
                return api_error(StatusCode::NOT_IMPLEMENTED,
                    "Squad writes require verified native player bindings and are unavailable for this live session");
            }
            let target_club_id = w.context_mgr.context.club.club_id;
            w.context_mgr.context.player.is_injured = false;
            w.context_mgr.context.player.is_suspended = false;

            for player in w.context_mgr.player_registry.values_mut() {
                if target_club_id == 0 || player.club_id == target_club_id {
                    player.is_injured = false;
                    player.is_suspended = false;
                }
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Cleared all injuries and suspensions for {} squad!", ctx.club.club_name),
                    "club": ctx.club,
                    "active_club": ctx.club
                })),
            )
        }
        "unlock_ige" => api_error(
            StatusCode::NOT_IMPLEMENTED,
            "The in-game editor unlock has no verified memory binding and is unavailable",
        ),
        other => {
            let action_str = match other {
                "heal_squad" => "heal_squad",
                "add_50m" => "boost_budget_50m",
                "sugar_daddy" => "sugar_daddy",
                "wipe_debt" => "wipe_debt",
                "max_facilities" => "max_facilities",
                act => act,
            };

            match w.context_mgr.apply_quick_action(action_str) {
                Ok(_) => {
                    let ctx = w.context_mgr.get_context();
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "status": "success",
                            "message": format!("Preset '{}' applied successfully to {}!", payload.preset, ctx.club.club_name),
                            "club": ctx.club,
                            "active_club": ctx.club
                        })),
                    )
                }
                Err(e) => (
                    core_status(&e),
                    Json(serde_json::json!({ "status": "error", "message": e.to_string() })),
                ),
            }
        }
    }
}

pub async fn update_nation(
    State(state): State<ServerState>,
    Json(payload): Json<NationDetails>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Nation(payload.id)]).await;
    let mut w = state.inner.write().await;
    let name = payload.name.clone();
    match w.context_mgr.update_nation(payload) {
        Ok(_) => {
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Nation {} updated successfully!", name),
                    "nation": ctx.nation,
                    "active_nation": ctx.nation
                })),
            )
        }
        Err(e) => (
            core_status(&e),
            Json(serde_json::json!({ "status": "error", "message": e.to_string() })),
        ),
    }
}

pub async fn apply_nation_preset(
    State(state): State<ServerState>,
    Json(payload): Json<NationPresetRequest>,
) -> impl IntoResponse {
    if let Some(id) = payload.nation_id {
        super::search::warm(&state, &[super::search::Warm::Nation(id)]).await;
    }
    let mut w = state.inner.write().await;
    if let Some(nid) = payload.nation_id {
        if let Err(error) = w.context_mgr.select_nation(nid) {
            return api_error(StatusCode::BAD_REQUEST, error);
        }
    }

    match payload.preset.as_str() {
        "golden_generation" => {
            if let Err(error) = w.context_mgr.apply_quick_action("golden_generation") {
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Triggered golden generation for {}!", ctx.nation.name),
                    "nation": ctx.nation,
                    "active_nation": ctx.nation
                })),
            )
        }
        "max_youth_rating" => {
            let mut nation = w.context_mgr.context.nation.clone();
            nation.youth_rating = 200;
            if let Err(error) = w.context_mgr.update_nation(nation) {
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Maximized youth rating to 200 for {}!", ctx.nation.name),
                    "nation": ctx.nation,
                    "active_nation": ctx.nation
                })),
            )
        }
        "clean_reputation" => {
            let mut nation = w.context_mgr.context.nation.clone();
            nation.reputation = 10000;
            nation.corruption_index = 0;
            if let Err(error) = w.context_mgr.update_nation(nation) {
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Cleaned reputation and eliminated corruption for {}!", ctx.nation.name),
                    "nation": ctx.nation,
                    "active_nation": ctx.nation
                })),
            )
        }
        "economic_powerhouse" => {
            let mut nation = w.context_mgr.context.nation.clone();
            nation.economic_factor = 20;
            nation.state_of_development = 2;
            nation.fa_financial_power = 20;
            nation.tax_rate = 15;
            if let Err(error) = w.context_mgr.update_nation(nation) {
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Upgraded {} to an economic powerhouse!", ctx.nation.name),
                    "nation": ctx.nation,
                    "active_nation": ctx.nation
                })),
            )
        }
        other => {
            match w.context_mgr.apply_quick_action(other) {
                Ok(_) => {
                    let ctx = w.context_mgr.get_context();
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "status": "success",
                            "message": format!("Nation preset '{}' applied successfully to {}!", payload.preset, ctx.nation.name),
                            "nation": ctx.nation,
                            "active_nation": ctx.nation
                        })),
                    )
                }
                Err(e) => (
                    core_status(&e),
                    Json(serde_json::json!({ "status": "error", "message": e.to_string() })),
                ),
            }
        }
    }
}

pub async fn update_competition(
    State(state): State<ServerState>,
    Json(payload): Json<CompetitionDetails>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Competition(payload.id)]).await;
    let mut w = state.inner.write().await;
    let name = payload.name.clone();
    match w.context_mgr.update_competition(payload) {
        Ok(_) => {
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Competition {} updated successfully!", name),
                    "competition": ctx.competition,
                    "active_competition": ctx.competition
                })),
            )
        }
        Err(e) => (
            core_status(&e),
            Json(serde_json::json!({ "status": "error", "message": e.to_string() })),
        ),
    }
}

pub async fn apply_competition_preset(
    State(state): State<ServerState>,
    Json(payload): Json<CompetitionPresetRequest>,
) -> impl IntoResponse {
    if let Some(id) = payload.competition_id {
        super::search::warm(&state, &[super::search::Warm::Competition(id)]).await;
    }
    let mut w = state.inner.write().await;
    if let Some(cid) = payload.competition_id {
        if let Err(error) = w.context_mgr.select_competition(cid) {
            return api_error(StatusCode::BAD_REQUEST, error);
        }
    }

    match payload.preset.as_str() {
        "relax_rules" => {
            if let Err(error) = w.context_mgr.apply_quick_action("relax_rules") {
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Relaxed squad rules and foreign quotas for {}!", ctx.competition.name),
                    "competition": ctx.competition,
                    "active_competition": ctx.competition
                })),
            )
        }
        "five_subs" => {
            let mut comp = w.context_mgr.context.competition.clone();
            comp.max_substitutes = 5;
            comp.max_bench_size = 12;
            comp.substitution_windows = 3;
            if let Err(error) = w.context_mgr.update_competition(comp) {
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Enforced 5 substitutes with 12 on bench for {}!", ctx.competition.name),
                    "competition": ctx.competition,
                    "active_competition": ctx.competition
                })),
            )
        }
        "boost_prize_pool" => {
            let mut comp = w.context_mgr.context.competition.clone();
            comp.winner_prize_money = comp.winner_prize_money.max(100_000_000) + 50_000_000;
            comp.tv_rights_pool = comp.tv_rights_pool.max(1_000_000_000) + 1_000_000_000;
            if let Err(error) = w.context_mgr.update_competition(comp) {
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Boosted prize pool and TV rights pool for {}!", ctx.competition.name),
                    "competition": ctx.competition,
                    "active_competition": ctx.competition
                })),
            )
        }
        "max_reputation" => {
            let mut comp = w.context_mgr.context.competition.clone();
            comp.reputation = 10000;
            if let Err(error) = w.context_mgr.update_competition(comp) {
                return api_error(StatusCode::BAD_REQUEST, error);
            }
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Maximized reputation to 10000 for {}!", ctx.competition.name),
                    "competition": ctx.competition,
                    "active_competition": ctx.competition
                })),
            )
        }
        other => {
            match w.context_mgr.apply_quick_action(other) {
                Ok(_) => {
                    let ctx = w.context_mgr.get_context();
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "status": "success",
                            "message": format!("Competition preset '{}' applied successfully to {}!", payload.preset, ctx.competition.name),
                            "competition": ctx.competition,
                            "active_competition": ctx.competition
                        })),
                    )
                }
                Err(e) => (
                    core_status(&e),
                    Json(serde_json::json!({ "status": "error", "message": e.to_string() })),
                ),
            }
        }
    }
}

pub async fn add_club_affiliate(
    State(state): State<ServerState>,
    Json(payload): Json<AffiliateActionRequest>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Club(payload.club_id)]).await;
    let mut w = state.inner.write().await;
    let affiliate = match payload.affiliate {
        Some(mut aff) => {
            if aff.affiliate_club_id == 0 {
                if let Some(id) = payload.affiliate_id {
                    aff.affiliate_club_id = id;
                }
            }
            aff
        }
        None => {
            if let Some(id) = payload.affiliate_id {
                ClubAffiliate {
                    affiliate_club_id: id,
                    affiliate_name: format!("Affiliate Club {}", id),
                    ..Default::default()
                }
            } else {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({
                        "status": "error",
                        "message": "Missing affiliate object or affiliate_id in request"
                    })),
                );
            }
        }
    };

    let aff_name = affiliate.affiliate_name.clone();
    match w.context_mgr.add_club_affiliate(payload.club_id, affiliate) {
        Ok(club) => {
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Affiliate {} added successfully to club {}!", aff_name, club.club_name),
                    "club": club,
                    "active_club": ctx.club
                })),
            )
        }
        Err(e) => (
            core_status(&e),
            Json(serde_json::json!({ "status": "error", "message": e.to_string() })),
        ),
    }
}

pub async fn remove_club_affiliate(
    State(state): State<ServerState>,
    Json(payload): Json<AffiliateActionRequest>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Club(payload.club_id)]).await;
    let mut w = state.inner.write().await;
    let aff_id = match payload.affiliate_id.or_else(|| payload.affiliate.as_ref().map(|a| a.affiliate_club_id)) {
        Some(id) if id != 0 => id,
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "status": "error",
                    "message": "Missing affiliate_id in request"
                })),
            );
        }
    };

    match w.context_mgr.remove_club_affiliate(payload.club_id, aff_id) {
        Ok(club) => {
            let ctx = w.context_mgr.get_context();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "success",
                    "message": format!("Affiliate {} removed successfully from club {}!", aff_id, club.club_name),
                    "club": club,
                    "active_club": ctx.club
                })),
            )
        }
        Err(e) => (
            core_status(&e),
            Json(serde_json::json!({ "status": "error", "message": e.to_string() })),
        ),
    }
}

/// Reads or writes the live league prize table (display-verified; payout source unconfirmed).
pub async fn competition_prizes(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::PrizeRequest>,
) -> impl IntoResponse {
    let writing = payload.prizes.is_some();
    // Only the driver is needed: copy it out and run the memory scan on a worker thread with no lock held.
    let Some(driver) = ({
        let r = state.inner.read().await;
        r.context_mgr.session.as_ref().filter(|s| s.bases.game_assembly_base.is_some()).map(|session| session.driver)
    }) else {
        return api_error(StatusCode::BAD_REQUEST, "Attach to FM26 first");
    };
    let result = tokio::task::spawn_blocking(move || {
        fmlev_core::context::prizes::competition_prizes_with(
            &driver,
            payload.teams,
            payload.first_prize,
            payload.last_prize,
            payload.tolerance,
            payload.prizes,
        )
    })
    .await;
    let result = match result {
        Ok(result) => result,
        Err(error) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, error),
    };
    match result {
        Ok(prizes) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "success",
                "message": if writing { "Prize money written. Reopen Competition > Rules to see it; season-end payout is unconfirmed." } else { "Prize money read." },
                "prizes": prizes
            })),
        ),
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}

/// Sets a player's native squad number; a teammate wearing it is swapped.
pub async fn update_squad_number(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::SquadNumberRequest>,
) -> impl IntoResponse {
    let number = payload.number.filter(|n| *n != 0);
    super::search::warm(&state, &[super::search::Warm::Player(payload.player_id)]).await;
    let mut w = state.inner.write().await;
    match w.context_mgr.update_squad_number(payload.player_id, number) {
        Ok(swapped) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "success",
                "message": match (number, swapped) {
                    (_, Some(other)) => format!("Squad number saved; swapped with player {other}. FM26 shows it after the next day."),
                    (Some(_), None) => "Squad number saved. FM26 shows it after the next day.".to_string(),
                    (None, None) => "Squad number cleared. FM26 shows it after the next day.".to_string(),
                },
                "swapped_with": swapped
            })),
        ),
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}

/// Extends a player's native contract expiry (default 1 year).
pub async fn extend_contract(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::ContractExtendRequest>,
) -> impl IntoResponse {
    let years = payload.years.unwrap_or(1);
    super::search::warm(&state, &[super::search::Warm::Player(payload.player_id)]).await;
    let mut w = state.inner.write().await;
    match w.context_mgr.extend_contract(payload.player_id, years) {
        Ok((old, new)) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "success",
                "message": format!("Contract extended from {old} to {new}. FM26 shows it after the next day."),
                "old_year": old,
                "new_year": new
            })),
        ),
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}

/// Terminates a player's contract in native memory, detaching contract, team, and agreement links,
/// and removing the player from team squad vectors. Releases the player as a free agent.
pub async fn terminate_contract(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::ContractTerminateRequest>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Player(payload.player_id)]).await;
    let mut w = state.inner.write().await;
    match w.context_mgr.terminate_contract(payload.player_id) {
        Ok(cleared_teams) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "success",
                "message": format!("Player contract terminated and detached from {} squad vector(s). Player is now a free agent.", cleared_teams.len()),
                "cleared_teams": cleared_teams
            })),
        ),
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}

/// Loan recall needs an in-game test of the relationship and squad updates.
pub async fn terminate_loan(Json(_): Json<crate::state::LoanTerminateRequest>) -> impl IntoResponse {
    api_error(StatusCode::NOT_IMPLEMENTED, "Loan recall is unavailable pending in-game verification")
}

/// Moves a contracted player to a destination club or team.
pub async fn move_player(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::PlayerMoveRequest>,
) -> impl IntoResponse {
    if payload.release_player_id.is_some() {
        return api_error(StatusCode::NOT_IMPLEMENTED, "Moving and releasing another player together is unavailable. The destination squad must already have a spare slot");
    }
    super::search::warm(&state, &[super::search::Warm::Player(payload.player_id)]).await;
    let mut w = state.inner.write().await;
    let Some(terms) = payload.wage_gbp.zip(payload.expiry_year).map(|(wage_gbp, expiry_year)| fmlev_core::native_transfer::NewContractTerms { wage_gbp, expiry_year }) else {
        return api_error(StatusCode::BAD_REQUEST, "A move needs the new weekly wage (wage_gbp) and the new expiry year (expiry_year): the contract at the new club must be filled in");
    };
    match w.context_mgr.move_player(payload.player_id, payload.target_club_id, payload.target_team_address, payload.fee_gbp, Some(terms), None) {
        Ok((from_team, to_team)) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "success",
                "message": "Player moved successfully to target team squad.",
                "from_team": format!("0x{:x}", from_team),
                "to_team": format!("0x{:x}", to_team),
            })),
        ),
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}

/// Signing requires a contract allocated and linked by the game.
pub async fn sign_player(Json(_): Json<crate::state::PlayerSignRequest>) -> impl IntoResponse {
    api_error(StatusCode::NOT_IMPLEMENTED, "Free-agent signing requires FM26 to create the contract")
}

/// Pending-transfer scheduling and instant completion require separate in-game verification.
pub async fn accelerate_transfer(Json(_): Json<crate::state::TransferAccelerateRequest>) -> impl IntoResponse {
    api_error(StatusCode::NOT_IMPLEMENTED, "Pending-transfer scheduling and completion are unavailable pending in-game verification")
}

/// Loan agreement creation is not implemented: loans require complex multi-club loan contract nodes.
pub async fn transfer_not_implemented() -> impl IntoResponse {
    api_error(
        StatusCode::NOT_IMPLEMENTED,
        fmlev_core::CoreError::InvalidValue("New loans require FM26 to create and link the loan agreement.".into()),
    )
}

/// Writes the active club's native balance and/or transfer budget (Club > Finances must be open).
pub async fn update_club_money(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::ClubMoneyRequest>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Club(payload.club_id)]).await;
    let mut w = state.inner.write().await;
    if let Err(error) = w.context_mgr.sync_live_context() {
        return api_error(StatusCode::BAD_REQUEST, error);
    }
    match w.context_mgr.update_club_money(payload.club_id, payload.balance, payload.transfer_budget) {
        Ok(club) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "success",
                "message": if payload.balance.is_none() && payload.transfer_budget.is_none() { "Club money read from the game." } else { "Club money saved. Reopen Club > Finances to see it." },
                "club": club
            })),
        ),
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}

/// Reads the verified native club values (read-only) so the UI loads real numbers.
pub async fn read_club_native(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::ClubNativeRequest>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Club(payload.club_id)]).await;
    let mut w = state.inner.write().await;
    match w.context_mgr.read_club_native(payload.club_id) {
        Ok(club) => (StatusCode::OK, Json(serde_json::json!({ "status": "success", "club": club }))),
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}

/// Read-only first-team squad occupancy of a club, so a transfer target with a spare slot can be chosen.
pub async fn club_squad_space(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::ClubSquadSpaceRequest>,
) -> impl IntoResponse {
    let Some(driver) = ({
        let r = state.inner.read().await;
        r.context_mgr.session.as_ref().map(|session| session.driver)
    }) else {
        return api_error(StatusCode::BAD_REQUEST, "Attach to FM26 first");
    };
    let club_id = payload.club_id;
    let result = tokio::task::spawn_blocking(move || {
        let club = fmlev_core::native_club::NativeClubRecord::discover(&driver, club_id)?;
        let space = club.first_team_squad_space(&driver)?;
        let members = club.first_team_members(&driver).unwrap_or_default();
        Ok::<_, fmlev_core::CoreError>((space, members))
    })
    .await;
    match result {
        Ok(Ok(((players, capacity, spare), members))) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "success", "club_id": club_id, "players": players, "capacity": capacity, "spare_slots": spare,
                "members": members.into_iter().map(|(id, name)| serde_json::json!({ "id": id, "name": name })).collect::<Vec<_>>()
            })),
        ),
        Ok(Err(error)) => api_error(core_status(&error), error),
        Err(error) => api_error(StatusCode::INTERNAL_SERVER_ERROR, error),
    }
}

pub async fn read_nation_native(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::NationNativeRequest>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Nation(payload.nation_id)]).await;
    let mut w = state.inner.write().await;
    match w.context_mgr.read_nation_native_with_rules(payload.nation_id) {
        Ok((nation, rules)) => (
            StatusCode::OK,
            Json(serde_json::json!({ "status": "success", "nation": nation, "nationality_rules": rules })),
        ),
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}

pub async fn read_competition_native(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::CompetitionNativeRequest>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Competition(payload.competition_id)]).await;
    let mut w = state.inner.write().await;
    match w.context_mgr.read_competition_native(payload.competition_id) {
        Ok(comp) => {
            let uid = w.context_mgr.competition_uid(payload.competition_id).ok();
            (StatusCode::OK, Json(serde_json::json!({ "status": "success", "competition": comp, "unique_id": uid })))
        }
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}

/// Sets tactical familiarity to the maximum for a player or his squad (native; same as the game's action).
pub async fn maximise_familiarity(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::FamiliarityRequest>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Player(payload.player_id)]).await;
    let mut w = state.inner.write().await;
    match w.context_mgr.maximise_familiarity(payload.player_id, payload.squad) {
        Ok((players, changed)) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "success",
                "message": format!("Tactical familiarity maximised for {players} player(s); {changed} values changed. Reopen the familiarity screen to see it."),
                "players": players,
                "changed": changed
            })),
        ),
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}

/// Allows or restores registration anytime on every competition the club is a proven member of.
pub async fn club_registration_anytime(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::ClubRegistrationRequest>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::Club(payload.club_id)]).await;
    let mut w = state.inner.write().await;
    match w.context_mgr.set_club_registration_anytime(payload.club_id, payload.enabled) {
        Ok(report) => {
            let message = if payload.enabled {
                format!("Registration allowed anytime on {} competition(s) of this club. Close and reopen the Registration screen.", report.competitions.iter().filter(|c| c.action == "opened" || c.action == "kept" && c.gate_after == Some(true) && c.competition.confirmed).count())
            } else {
                format!("Registration rules restored on {} competition(s). Close and reopen the Registration screen.", report.competitions.iter().filter(|c| c.action == "restored").count())
            };
            let mut body = serde_json::to_value(&report).unwrap_or_default();
            body["status"] = "success".into();
            body["message"] = message.into();
            (StatusCode::OK, Json(body))
        }
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}

/// Allows or restores squad registration outside the window for one competition.
pub async fn registration_anytime(
    State(state): State<ServerState>,
    Json(payload): Json<crate::state::RegistrationRequest>,
) -> impl IntoResponse {
    super::search::warm(&state, &[super::search::Warm::CompetitionRecord(payload.comp_index, payload.comp_uid)]).await;
    let mut w = state.inner.write().await;
    let result = w.context_mgr.set_registration_anytime(payload.comp_index, payload.comp_uid, payload.enabled);
    let driver = super::search::live_driver(&w.context_mgr);
    drop(w);
    match result {
        Ok(result) => {
            // An open Registration screen keeps its own copy of the rules.
            let sessions = match driver {
                Some(driver) => tokio::task::spawn_blocking(move || {
                    fmlev_core::native_registration::competition_record(&driver, payload.comp_index, payload.comp_uid)
                        .and_then(|comp| fmlev_core::context::registration::sync_registration_sessions(&driver, &[comp]))
                        .map_err(|error| error.to_string())
                }).await.unwrap_or_else(|error| Err(error.to_string())),
                None => Err("FM26 detached".into()),
            };
            (StatusCode::OK, Json(serde_json::json!({
                "status": "success",
                "message": if payload.enabled { "Registration allowed anytime. Close and reopen the Registration screen." } else { "Registration rules restored. Close and reopen the Registration screen." },
                "sessions_updated": sessions.as_ref().ok(),
                "session_note": sessions.err(),
                "manager_flag": result.manager_flag,
                "squad_number_flag": result.squad_number_flag,
                "competition_gate": result.competition_gate,
                "no_deadline_rule": result.rule_flag
            })))
        }
        Err(error) => api_error(StatusCode::BAD_REQUEST, error),
    }
}
