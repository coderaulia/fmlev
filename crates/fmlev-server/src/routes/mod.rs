mod player_morale;
pub(crate) mod player_freeze;
mod player_loan;
mod welfare;
mod player_promises;
pub mod club_finance;
pub mod club_debts;
pub mod board;
pub mod competition_extra;
pub mod context;
pub mod deals;
pub mod eligibility;
pub mod homegrown;
pub mod memory;
pub mod roles;
pub mod search;
pub mod settings;
pub mod squad_tools;
pub mod staff;

pub use club_finance::*;
pub use club_debts::*;
pub use board::*;
pub use context::*;
pub use eligibility::*;
pub use homegrown::{read_homegrown, set_homegrown};
pub use memory::*;
pub use roles::*;
pub use search::{scout_entities, search_entities, search_rebuild, search_status};
pub use settings::*;
pub use staff::*;

use axum::{
    extract::Request,
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};

use crate::state::ServerState;

pub(crate) fn api_error(
    status: StatusCode,
    error: impl std::fmt::Display,
) -> (StatusCode, Json<serde_json::Value>) {
    (
        status,
        Json(serde_json::json!({ "status": "error", "message": error.to_string() })),
    )
}

pub fn create_router(state: ServerState) -> Router {
    Router::new()
        .route("/", get(serve_ui))
        .route("/api/status", get(get_status))
        .route("/api/overlay/ready", get(|axum::extract::State(state): axum::extract::State<ServerState>| async move {
            Json(serde_json::json!({ "ready": crate::overlay_ready(&state).await }))
        }))
        .route("/api/settings", get(get_settings).post(update_settings))
        .route("/api/context", get(get_context))
        .route("/api/search", get(search_entities))
        .route("/api/scout", get(scout_entities))
        .route("/api/search/status", get(search_status))
        .route("/api/search/rebuild", post(search_rebuild))
        .route("/api/players/discover", post(discover_players))
        .route("/api/context/select", post(select_context))
        .route("/api/player/update", post(update_player))
        .route("/api/player/morale", post(player_morale::read).put(player_morale::update))
        .route("/api/player/freeze", get(player_freeze::read).put(player_freeze::start).delete(player_freeze::stop))
        .route("/api/player/welfare", post(welfare::read).put(welfare::update))
        .route("/api/club/welfare", post(welfare::update_squad))
        .route("/api/player/loan", post(player_loan::read).put(player_loan::schedule_return))
        .route("/api/player/promises", post(player_promises::read).put(player_promises::extend))
        .route("/api/player/eligibility", post(player_eligibility))
        .route("/api/player/homegrown", post(read_homegrown))
        .route("/api/player/homegrown/set", post(set_homegrown))
        .route("/api/staff/search", post(search_staff))
        .route("/api/staff/open", post(open_staff))
        .route("/api/player/open", post(open_game_player))
        .route("/api/staff/native", post(read_staff_native))
        .route("/api/staff/update", post(update_staff))
        .route("/api/staff/information", post(read_staff_information))
        .route("/api/staff/contract", post(read_staff_contract))
        .route("/api/staff/information/update", post(staff_write_unsupported))
        .route("/api/staff/contract/update", post(update_staff_contract))
        .route("/api/roles", get(list_roles))
        .route("/api/player/role-preset", post(role_preset_proposal))
        .route("/api/player/preset", post(apply_player_preset))
        .route("/api/player/squad-number", post(update_squad_number))
        .route("/api/player/contract/extend", post(extend_contract))
        .route("/api/player/contract/terminate", post(terminate_contract))
        .route("/api/player/loan/terminate", post(terminate_loan))
        .route("/api/transfer/move", post(move_player))
        .route("/api/transfer/sign", post(sign_player))
        .route("/api/transfer/accelerate", post(accelerate_transfer))
        .route("/api/transfer/loan", post(transfer_not_implemented))
        .route("/api/deals/club", post(deals::deals_for_club))
        .route("/api/deals/player", post(deals::deals_for_player))
        .route("/api/deals/update", post(deals::update_deal))
        .route("/api/player/familiarity", post(maximise_familiarity))
        .route("/api/club/update", post(update_club))
        .route("/api/club/money", post(update_club_money))
        .route("/api/club/native", post(read_club_native))
        .route("/api/club/embargo", post(read_club_embargo_native))
        .route("/api/club/embargo/update", post(update_club_embargo))
        .route("/api/club/finances/statements", post(read_club_statements))
        .route("/api/club/squad-space", post(club_squad_space))
        .route("/api/club/loans", post(read_club_loans))
        .route("/api/club/loans/update", post(update_club_loan))
        .route("/api/club/loans/clear", post(clear_club_loans))
        .route("/api/club/sponsors", post(read_club_sponsors))
        .route("/api/club/sponsors/update", post(update_club_sponsor))
        .route("/api/club/board", post(read_club_board))
        .route("/api/club/board/update", post(update_club_board))
        .route("/api/club/status", post(read_club_status))
        .route("/api/club/status/update", post(update_club_status))
        .route("/api/nation/native", post(read_nation_native))
        .route("/api/competition/native", post(read_competition_native))
        .route("/api/club/preset", post(apply_club_preset))
        .route("/api/club/squad-tool", post(squad_tools::club_squad_tool))
        .route("/api/manager/unsackable", get(squad_tools::read_unsackable).post(squad_tools::update_unsackable))
        .route("/api/nation/update", post(update_nation))
        .route("/api/nation/preset", post(apply_nation_preset))
        .route("/api/competition/update", post(update_competition))
        .route("/api/competition/preset", post(apply_competition_preset))
        .route("/api/competition/prizes", post(competition_prizes))
        .route("/api/competition/registration", post(registration_anytime))
        .route("/api/club/registration", post(club_registration_anytime))
        .route("/api/competition/details", post(competition_extra::read_competition_details))
        .route("/api/competition/details/update", post(competition_extra::update_competition_details))
        .route("/api/competition/prizes/native", post(competition_extra::read_native_prizes))
        .route("/api/competition/prizes/native/update", post(competition_extra::update_native_prizes))
        .route("/api/competition/table", post(competition_extra::read_competition_table))
        .route("/api/awards", get(competition_extra::search_awards))
        .route("/api/awards/get", post(competition_extra::read_award))
        .route("/api/awards/update", post(competition_extra::update_award))
        .route("/api/club/affiliate/add", post(add_club_affiliate))
        .route("/api/club/affiliate/remove", post(remove_club_affiliate))
        .route("/api/attach", post(attach_process))
        .route("/api/maps", get(get_maps))
        .route("/api/mem/read", post(read_memory))
        .route("/api/mem/write", post(write_memory))
        .route("/api/mem/scan", post(scan_memory))
        .route("/api/mem/scan/next", post(scan_memory_next))
        .route("/api/actions/heal", post(heal_action))
        .route("/api/actions/finances", post(finances_action))
        .route("/api/actions/godmode", post(godmode_action))
        .route("/api/offsets", get(get_offsets))
        .layer(middleware::from_fn(local_requests_only))
        .with_state(state)
}

/// True for `localhost`, `127.0.0.1` or `[::1]`, with or without scheme, port and path.
fn is_local_authority(value: &str) -> bool {
    let rest = value.split_once("://").map_or(value, |(_, rest)| rest);
    let authority = rest.split('/').next().unwrap_or("");
    let host = if authority.starts_with('[') {
        authority.split(']').next().map(|h| format!("{h}]")).unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or("").to_string()
    };
    matches!(host.to_ascii_lowercase().as_str(), "localhost" | "127.0.0.1" | "[::1]")
}

/// Every route can write FM26 memory, so only the app's own pages and local tools may call it:
/// a foreign `Origin` (another website) or `Host` (DNS rebinding) is rejected. Requests without
/// an `Origin` header (curl, scripts) are allowed because the server only listens on 127.0.0.1.
async fn local_requests_only(request: Request, next: Next) -> Response {
    let headers = request.headers();
    let foreign = |name| {
        headers
            .get(name)
            .is_some_and(|v: &axum::http::HeaderValue| !v.to_str().is_ok_and(is_local_authority))
    };
    if foreign(header::HOST) || foreign(header::ORIGIN) {
        return api_error(StatusCode::FORBIDDEN, "Requests are only accepted from the local fmlev UI").into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::is_local_authority;

    #[test]
    fn only_loopback_authorities_are_local() {
        for ok in ["localhost:41789", "http://127.0.0.1:41789", "http://localhost", "[::1]:41789", "http://LOCALHOST:41789/x"] {
            assert!(is_local_authority(ok), "{ok}");
        }
        for bad in ["evil.com", "http://evil.com:41789", "localhost.evil.com", "http://127.0.0.1.evil.com", "null", ""] {
            assert!(!is_local_authority(bad), "{bad}");
        }
    }
}

/// HTTP status for a core error: bad input is the caller's (400), an unknown player is 404, a missing module
/// or no scan candidates means the game is not in the expected state (409); memory or runtime failures stay 500.
pub(crate) fn core_status(error: &fmlev_core::CoreError) -> StatusCode {
    use fmlev_core::CoreError;
    match error {
        CoreError::Unsupported(_) => StatusCode::NOT_IMPLEMENTED,
        CoreError::InvalidValue(_) => StatusCode::BAD_REQUEST,
        CoreError::PlayerNotFound(_) => StatusCode::NOT_FOUND,
        CoreError::ModuleNotLoaded(_) | CoreError::NoScanCandidates => StatusCode::CONFLICT,
        CoreError::Memory(_) | CoreError::Il2Cpp(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}
