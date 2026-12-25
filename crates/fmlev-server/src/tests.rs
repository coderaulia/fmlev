use super::*;
use axum::{
    body::{to_bytes, Body},
    extract::{Query, State},
    http::{Request, StatusCode},
    response::IntoResponse,
    Json,
};
use std::sync::Arc;
use tokio::sync::RwLock;
use tower::ServiceExt;

use fmlev_core::{
    ClubAffiliate, CompetitionDetails, GameContextManager, NationDetails, Player,
};

fn offline_app_state() -> AppState {
    AppState {
        pid: None,
        exe_path: None,
        is_proton: false,
        wine_prefix: None,
        game_assembly_base: None,
        unity_player_base: None,
        fm_exe_base: None,
        is_attached: false,
        scan_results: Vec::new(),
        last_scan_type: String::new(),
        context_mgr: GameContextManager::new_offline(),
        settings: Default::default(),
        settings_path: None,
    }
}

#[tokio::test]
async fn partial_attribute_http_update_preserves_other_player_data() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let original = state.inner.read().await.context_mgr.get_context().player;
    let app = create_router(state);
    let response = app
        .oneshot(
            Request::post("/api/player/update")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "id": original.id, "attributes": {"passing": 15},
                        "changed_fields": ["attributes.passing"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    let actual: Player = serde_json::from_value(body["player"].clone()).unwrap();
    assert_eq!(actual.attributes.passing, 15);
    assert_eq!(actual.name, original.name);
    assert_eq!(actual.current_ability, original.current_ability);
    assert_eq!(actual.contract, original.contract);
}

#[test]
fn test_parse_hex_or_dec_address() {
    assert_eq!(parse_hex_or_dec_address("0x18218e590"), Some(0x18218e590));
    assert_eq!(
        parse_hex_or_dec_address("0X7FF418290000"),
        Some(0x7ff418290000)
    );
    assert_eq!(parse_hex_or_dec_address("18218e590"), Some(0x18218e590));
    assert_eq!(parse_hex_or_dec_address("4096"), Some(4096));
    assert_eq!(parse_hex_or_dec_address("\"0x1000\""), Some(0x1000));
    assert_eq!(parse_hex_or_dec_address("invalid_address"), None);
}

#[test]
fn test_offsets_json_embed() {
    let parsed: serde_json::Value =
        serde_json::from_str(DEFAULT_OFFSETS_JSON).expect("valid json");
    assert_eq!(parsed["version"], "26.0.0");
    assert!(parsed["singletons"]["World"].is_object());
}

#[test]
fn test_embedded_ui_html() {
    let ui = embedded_ui_html();
    assert!(!ui.contains("@STYLES") && !ui.contains("@PAGES") && !ui.contains("@SCRIPTS"));
    let manifest: serde_json::Value = serde_json::from_str(include_str!("ui/manifest.json")).unwrap();
    let listed: Vec<String> = ["styles", "pages", "scripts"].iter().flat_map(|g| manifest[*g].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string())).collect();
    assert_eq!(crate::ui_bundle::ui_files(), listed);
    assert!(ui.contains("<!DOCTYPE html>"));
    assert!(ui.contains("fmlev 26"));
    assert!(ui.contains("Squad God Mode"));
    assert!(ui.contains("Player Editor"));
    assert!(ui.contains("Club Finances"));
    assert!(ui.contains("Memory Scanner"));
}

#[test]
fn test_game_context_manager_defaults() {
    let state = offline_app_state();
    let ctx = state.context_mgr.get_context();
    assert_eq!(ctx.player.name, "Erling Haaland");
    assert_eq!(ctx.player.current_ability, 188);
    assert_eq!(ctx.player.potential_ability, 195);
    assert_eq!(ctx.player.attributes.finishing, 19);

    assert_eq!(ctx.club.club_name, "Manchester City");
    assert_eq!(ctx.club.training_facilities, 20);
}

#[test]
fn test_context_search_players_and_clubs() {
    let state = offline_app_state();
    let res = state.context_mgr.search("haaland");
    assert!(!res.players.is_empty());
    assert_eq!(res.players[0].name, "Erling Haaland");

    let res_club = state.context_mgr.search("Arsenal");
    assert!(!res_club.clubs.is_empty());
    assert_eq!(res_club.clubs[0].club_name, "Arsenal");
}

#[tokio::test]
async fn test_get_context_endpoint() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let response = get_context(State(state)).await.into_response();
    assert_eq!(response.status(), StatusCode::OK);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(json["game_name"], "Football Manager 26");
    assert!(json["nation"].is_object());
    assert_eq!(json["nation"]["name"], "England");
    assert!(json["competition"].is_object());
    assert_eq!(json["competition"]["name"], "Premier League");

    assert!(json["nations"].is_array());
    assert!(!json["nations"].as_array().unwrap().is_empty());
    assert!(json["competitions"].is_array());
    assert!(!json["competitions"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn test_search_entities_endpoint() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let query = SearchQuery {
        q: "Brazil".to_string(),
        ..Default::default()
    };
    let response = search_entities(State(state), Query(query)).await.into_response();
    assert_eq!(response.status(), StatusCode::OK);

    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(json["query"], "Brazil");
    assert!(json["nations"].is_array());
    assert!(!json["nations"].as_array().unwrap().is_empty());
    assert_eq!(json["nation"]["name"], "Brazil");
}

#[tokio::test]
async fn test_update_nation_and_presets() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));

    // 1. Update nation
    let mut nation = NationDetails::default();
    nation.name = "Testland".to_string();
    nation.reputation = 9500;
    nation.youth_rating = 180;
    nation.tax_rate = 20;

    let res = update_nation(State(state.clone()), Json(nation.clone())).await.into_response();
    assert_eq!(res.status(), StatusCode::OK);

    let r = state.inner.read().await;
    assert_eq!(r.context_mgr.context.nation.name, "Testland");
    assert_eq!(r.context_mgr.context.nation.youth_rating, 180);
    drop(r);

    // 2. Preset golden_generation
    let req = NationPresetRequest {
        preset: "golden_generation".to_string(),
        nation_id: None,
    };
    let res = apply_nation_preset(State(state.clone()), Json(req)).await.into_response();
    assert_eq!(res.status(), StatusCode::OK);

    let r = state.inner.read().await;
    assert_eq!(r.context_mgr.context.nation.youth_rating, 200);
    assert_eq!(r.context_mgr.context.nation.youth_facilities_avg, 20);
    drop(r);

    // 3. Preset max_youth_rating
    let req = NationPresetRequest {
        preset: "max_youth_rating".to_string(),
        nation_id: None,
    };
    let res = apply_nation_preset(State(state.clone()), Json(req)).await.into_response();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        state.inner.read().await.context_mgr.context.nation.youth_rating,
        200
    );

    // 4. Preset clean_reputation
    let req = NationPresetRequest {
        preset: "clean_reputation".to_string(),
        nation_id: None,
    };
    let res = apply_nation_preset(State(state.clone()), Json(req)).await.into_response();
    assert_eq!(res.status(), StatusCode::OK);
    let r = state.inner.read().await;
    assert_eq!(r.context_mgr.context.nation.reputation, 10000);
    assert_eq!(r.context_mgr.context.nation.corruption_index, 0);
}

#[tokio::test]
async fn test_update_competition_and_presets() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));

    // 1. Update competition
    let mut comp = CompetitionDetails::default();
    comp.name = "Super Champions League".to_string();
    comp.max_substitutes = 7;
    comp.max_bench_size = 14;
    comp.winner_prize_money = 80_000_000;

    let res = update_competition(State(state.clone()), Json(comp)).await.into_response();
    assert_eq!(res.status(), StatusCode::OK);

    let r = state.inner.read().await;
    assert_eq!(r.context_mgr.context.competition.name, "Super Champions League");
    assert_eq!(r.context_mgr.context.competition.max_substitutes, 7);
    drop(r);

    // 2. Preset relax_rules
    let req = CompetitionPresetRequest {
        preset: "relax_rules".to_string(),
        competition_id: None,
    };
    let res = apply_competition_preset(State(state.clone()), Json(req)).await.into_response();
    assert_eq!(res.status(), StatusCode::OK);

    let r = state.inner.read().await;
    assert_eq!(r.context_mgr.context.competition.max_foreign_players, 99);
    assert_eq!(r.context_mgr.context.competition.max_bench_size, 12);
    drop(r);

    // 3. Preset five_subs
    let req = CompetitionPresetRequest {
        preset: "five_subs".to_string(),
        competition_id: None,
    };
    let res = apply_competition_preset(State(state.clone()), Json(req)).await.into_response();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        state
            .inner
            .read()
            .await
            .context_mgr
            .context
            .competition
            .max_substitutes,
        5
    );

    // 4. Preset boost_prize_pool
    let req = CompetitionPresetRequest {
        preset: "boost_prize_pool".to_string(),
        competition_id: None,
    };
    let res = apply_competition_preset(State(state.clone()), Json(req)).await.into_response();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        state
            .inner
            .read()
            .await
            .context_mgr
            .context
            .competition
            .winner_prize_money
            >= 150_000_000
    );
}

#[tokio::test]
async fn test_club_affiliates_add_and_remove() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));

    let affiliate = ClubAffiliate {
        affiliate_club_id: 8888,
        affiliate_name: "Girona FC".to_string(),
        is_parent: false,
        first_option_to_buy: true,
        send_players_on_loan: true,
        shared_scouting: true,
        annual_fee: 500_000,
        work_permit_haven: true,
    };

    let add_req = AffiliateActionRequest {
        club_id: 1001,
        affiliate: Some(affiliate),
        affiliate_id: Some(8888),
    };

    let res = add_club_affiliate(State(state.clone()), Json(add_req)).await.into_response();
    assert_eq!(res.status(), StatusCode::OK);

    let r = state.inner.read().await;
    let club = r.context_mgr.club_registry.get(&1001).unwrap();
    assert!(club.affiliates.iter().any(|a| a.affiliate_club_id == 8888));
    drop(r);

    let rem_req = AffiliateActionRequest {
        club_id: 1001,
        affiliate: None,
        affiliate_id: Some(8888),
    };

    let res = remove_club_affiliate(State(state.clone()), Json(rem_req)).await.into_response();
    assert_eq!(res.status(), StatusCode::OK);

    let r = state.inner.read().await;
    let club = r.context_mgr.club_registry.get(&1001).unwrap();
    assert!(!club.affiliates.iter().any(|a| a.affiliate_club_id == 8888));
}

#[tokio::test]
async fn test_router_integration_new_routes() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);

    // 1. GET /api/context
    let req = Request::builder()
        .method("GET")
        .uri("/api/context")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 2. POST /api/nation/preset
    let body = serde_json::to_string(&serde_json::json!({
        "preset": "golden_generation"
    }))
    .unwrap();
    let req = Request::builder()
        .method("POST")
        .uri("/api/nation/preset")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 3. POST /api/competition/preset
    let body = serde_json::to_string(&serde_json::json!({
        "preset": "relax_rules"
    }))
    .unwrap();
    let req = Request::builder()
        .method("POST")
        .uri("/api/competition/preset")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 4. POST /api/club/affiliate/add
    let body = serde_json::to_string(&serde_json::json!({
        "club_id": 1001,
        "affiliate": {
            "affiliate_club_id": 9999,
            "affiliate_name": "Yokohama F. Marinos",
            "annual_fee": 200000
        }
    }))
    .unwrap();
    let req = Request::builder()
        .method("POST")
        .uri("/api/club/affiliate/add")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 5. POST /api/club/affiliate/remove
    let body = serde_json::to_string(&serde_json::json!({
        "club_id": 1001,
        "affiliate_id": 9999
    }))
    .unwrap();
    let req = Request::builder()
        .method("POST")
        .uri("/api/club/affiliate/remove")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_player_update_persists_across_context_polls() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state.clone());

    // 1. Select player 73 (Zulkifli Lukmansyah)
    let select_body = serde_json::to_string(&serde_json::json!({
        "player_id": 73
    }))
    .unwrap();
    let req = Request::builder()
        .method("POST")
        .uri("/api/context/select")
        .header("content-type", "application/json")
        .body(Body::from(select_body))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Verify player is Zulkifli Lukmansyah at Persib
    {
        let r = state.inner.read().await;
        assert_eq!(r.context_mgr.context.player.id, 73);
        assert_eq!(r.context_mgr.context.player.name, "Zulkifli Lukmansyah");
        assert_eq!(r.context_mgr.context.player.club_name, "Persib");
        assert_eq!(r.context_mgr.context.club.club_name, "Persib");
    }

    // 2. User edits player attributes via /api/player/update
    let mut p = {
        let r = state.inner.read().await;
        r.context_mgr.context.player.clone()
    };
    p.attributes.finishing = 20;
    p.attributes.passing = 20;
    p.attributes.pace = 20;
    p.current_ability = 195;

    let update_body = serde_json::to_string(&p).unwrap();
    let req = Request::builder()
        .method("POST")
        .uri("/api/player/update")
        .header("content-type", "application/json")
        .body(Body::from(update_body))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Verify player was marked user_modified
    {
        let r = state.inner.read().await;
        assert!(r.context_mgr.context.player.user_modified);
        assert!(r.context_mgr.user_modified_players.contains(&73));
        assert_eq!(r.context_mgr.context.player.attributes.finishing, 20);
    }

    // 3. Simulate continuous UI polling of /api/context (which calls sync_live_context)
    for _ in 0..5 {
        let req = Request::builder()
            .method("GET")
            .uri("/api/context")
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let body_bytes = axum::body::to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
        let json_val: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();

        assert_eq!(json_val["player"]["id"], 73);
        assert_eq!(json_val["player"]["attributes"]["finishing"], 20);
        assert_eq!(json_val["player"]["attributes"]["passing"], 20);
        assert_eq!(json_val["player"]["attributes"]["pace"], 20);
        assert_eq!(json_val["player"]["current_ability"], 195);
        assert_eq!(json_val["player"]["club_name"], "Persib");
        assert_eq!(json_val["player"]["user_modified"], true);
        assert_eq!(json_val["club"]["club_name"], "Persib");
    }
}

#[tokio::test]
async fn failed_selection_and_presets_never_report_success() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let original = state.inner.read().await.context_mgr.context.player.clone();
    let app = create_router(state.clone());
    for (route, body) in [
        ("/api/context/select", serde_json::json!({"player_id": -999})),
        (
            "/api/player/preset",
            serde_json::json!({"player_id": -999, "preset": "boost_all_2"}),
        ),
        (
            "/api/club/preset",
            serde_json::json!({"club_id": -999, "preset": "morale_squad"}),
        ),
        (
            "/api/nation/preset",
            serde_json::json!({"nation_id": -999, "preset": "golden_generation"}),
        ),
        (
            "/api/competition/preset",
            serde_json::json!({"competition_id": -999, "preset": "five_subs"}),
        ),
        (
            "/api/club/preset",
            serde_json::json!({"preset": "unlock_ige"}),
        ),
        (
            "/api/actions/godmode",
            serde_json::json!({"action": "unlock_debug_menu"}),
        ),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::post(route)
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(!response.status().is_success(), "{route} must propagate failure");
        let bytes = axum::body::to_bytes(response.into_body(), 65536).await.unwrap();
        let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(data["status"], "error");
    }
    assert_eq!(
        state.inner.read().await.context_mgr.context.player.attributes,
        original.attributes
    );
}

#[tokio::test]
async fn live_preset_errors_are_propagated_without_registry_changes() {
    let mut app = offline_app_state();
    let session = fmlev_core::LiveSession::with_bases(
        std::process::id() as i32,
        fmlev_mem::ModuleBases {
            game_assembly_base: Some(0x10000),
            ..Default::default()
        },
        fmlev_il2cpp::OffsetsRegistry::default(),
    );
    app.context_mgr.session = Some(session);
    let original = app.context_mgr.context.nation.youth_rating;
    let original_player = app.context_mgr.context.player.clone();
    let state = ServerState::from_inner(Arc::new(RwLock::new(app)));
    let router = create_router(state.clone());
    for (route, body) in [
        ("/api/player/preset", r#"{"preset":"heal"}"#),
        ("/api/club/preset", r#"{"preset":"heal_squad"}"#),
        ("/api/actions/godmode", r#"{"action":"cure_injuries"}"#),
    ] {
        let response = router.clone().oneshot(json_post(route, body)).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{route}");
    }
    let player = state.inner.read().await.context_mgr.context.player.clone();
    assert_eq!((player.condition, player.sharpness, player.is_injured),
        (original_player.condition, original_player.sharpness, original_player.is_injured));
    let response = apply_nation_preset(
        State(state.clone()),
        Json(NationPresetRequest {
            preset: "max_youth_rating".into(),
            nation_id: None,
        }),
    )
    .await
    .into_response();
    assert!(!response.status().is_success());
    assert_eq!(
        state.inner.read().await.context_mgr.context.nation.youth_rating,
        original
    );
}

#[test]
fn memory_write_values_reject_truncation_and_malformed_bytes() {
    for (kind, value) in [
        ("u8", serde_json::json!(256)),
        ("u16", serde_json::json!(-1)),
        ("i32", serde_json::json!(2147483648_i64)),
        ("u64", serde_json::json!("123")),
        ("bytes", serde_json::json!([1, 256])),
        ("bytes", serde_json::json!("01 ZZ 02")),
    ] {
        assert!(!valid_memory_value(kind, &value));
    }
    assert!(valid_memory_value("u8", &serde_json::json!(0)));
    assert!(valid_memory_value("bytes", &serde_json::json!("00 ff 0x12")));
}

#[tokio::test]
async fn memory_routes_round_trip_values_and_reject_invalid_writes() {
    let mut app_state = offline_app_state();
    app_state.pid = Some(std::process::id() as i32);
    let app = create_router(ServerState::from_inner(Arc::new(RwLock::new(app_state))));
    let mut buffer = [0u8; 32];
    let address = format!("0x{:x}", buffer.as_mut_ptr() as usize);
    for (kind, value) in [
        ("u8", serde_json::json!(255)),
        ("u16", serde_json::json!(65535)),
        ("u32", serde_json::json!(4294967295_u64)),
        ("u64", serde_json::json!(u64::MAX)),
        ("i32", serde_json::json!(-123)),
        ("i64", serde_json::json!(-123456789012_i64)),
        ("f32", serde_json::json!(1.25)),
    ] {
        let body = serde_json::json!({"address": address, "type": kind, "value": value});
        let response = app
            .clone()
            .oneshot(
                Request::post("/api/mem/write")
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "write {kind}");
        let body = serde_json::json!({"address": address, "type": kind});
        let response = app
            .clone()
            .oneshot(
                Request::post("/api/mem/read")
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "read {kind}");
        let bytes = axum::body::to_bytes(response.into_body(), 65536).await.unwrap();
        let actual: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(actual["value"], value, "round trip {kind}");
    }
    let previous = buffer;
    let body = serde_json::json!({"address": address, "type": "bytes", "value": "01 ZZ 02"});
    let response = app
        .oneshot(
            Request::post("/api/mem/write")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(buffer, previous);
}

#[tokio::test]
async fn test_contract_and_transfer_routes() {
    let app_state = offline_app_state();
    let app = create_router(ServerState::from_inner(Arc::new(RwLock::new(app_state))));

    // Signing needs a game-created contract, even with the old opt-in.
    for body in [
        r#"{"player_id":5,"target_club_id":9,"wage_gbp":1000,"expiry_year":2027}"#,
        r#"{"player_id":5,"target_club_id":9,"wage_gbp":1000,"expiry_year":2027,"experimental":true}"#,
    ] {
        let response = app.clone().oneshot(json_post("/api/transfer/sign", body)).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    }
    let unknown = app.clone().oneshot(json_post("/api/transfer/sign", r#"{"player_id":5,"extra":1}"#)).await.unwrap();
    assert!(unknown.status().is_client_error());

    // 1b. Pending transfer acceleration stays unavailable until verified
    let accelerate_body = serde_json::json!({ "player_id": 1, "instant": true, "experimental": true });
    let response = app
        .clone()
        .oneshot(
            Request::post("/api/transfer/accelerate")
                .header("content-type", "application/json")
                .body(Body::from(accelerate_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);

    // 2. Terminate contract with offline state should fail gracefully (no live session)
    let body = serde_json::json!({ "player_id": 1, "experimental": true });
    let response = app
        .clone()
        .oneshot(
            Request::post("/api/player/contract/terminate")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // 3. Move player with offline state should fail gracefully (no live session)
    let body = serde_json::json!({ "player_id": 1, "target_club_id": 100, "experimental": true });
    let response = app
        .oneshot(
            Request::post("/api/transfer/move")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn settings_route_updates_validates_and_rejects_unknown_fields() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state.clone());
    let post = |body: &str| {
        Request::builder()
            .method("POST")
            .uri("/api/settings")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };

    let ok = app.clone().oneshot(post(r#"{"currency":"EUR","wage_period":"yearly"}"#)).await.unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    {
        let r = state.inner.read().await;
        assert_eq!(r.settings.currency, "EUR");
        assert_eq!(r.settings.wage_period, fmlev_core::settings::WagePeriod::Yearly);
    }

    let bad_code = app.clone().oneshot(post(r#"{"currency":"XXX"}"#)).await.unwrap();
    assert_eq!(bad_code.status(), StatusCode::BAD_REQUEST);
    let custom_rate = app.clone().oneshot(post(r#"{"currency":"EUR","rate":2.0}"#)).await.unwrap();
    assert!(custom_rate.status().is_client_error());
    assert_eq!(state.inner.read().await.settings.currency, "EUR");

    let get = app
        .oneshot(Request::builder().uri("/api/settings").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&to_bytes(get.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(body["settings"]["currency"], "EUR");
    assert!(body["currencies"].as_array().unwrap().len() >= 5);
}

fn post_role(body: String) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/player/role-preset")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn role_preset_route_returns_a_proposal_without_changing_the_player() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state.clone());
    let id = state.inner.read().await.context_mgr.get_context().player.id;

    // The offline fixture's attributes were never read from a game: no proposal is built on them.
    let refused = app
        .clone()
        .oneshot(post_role(format!(r#"{{"player_id":{id},"role_id":"poacher","level":2}}"#)))
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);

    {
        let mut w = state.inner.write().await;
        let mut value = serde_json::to_value(&w.context_mgr.context.player.attributes).unwrap();
        for field in value.as_object_mut().unwrap().values_mut() {
            *field = serde_json::json!(8);
        }
        w.context_mgr.context.player.attributes = serde_json::from_value(value).unwrap();
    }
    let before = state.inner.read().await.context_mgr.get_context().player;

    let ok = app
        .clone()
        .oneshot(post_role(format!(r#"{{"player_id":{id},"role_id":"poacher","level":3}}"#)))
        .await
        .unwrap();
    let status = ok.status();
    let body: serde_json::Value = serde_json::from_slice(&to_bytes(ok.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["proposal"]["role_id"], "poacher");
    assert_eq!(body["proposal"]["role_data_verified"], false);
    assert_eq!(body["proposal"]["ca_mode"], "raise_to_fit");

    for bad in [
        format!(r#"{{"player_id":{id},"role_id":"nope","level":1}}"#),
        format!(r#"{{"player_id":{id},"role_id":"poacher","level":9}}"#),
    ] {
        let response = app.clone().oneshot(post_role(bad)).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    let unknown_field = app
        .oneshot(post_role(format!(r#"{{"player_id":{id},"role_id":"poacher","level":1,"write":true}}"#)))
        .await
        .unwrap();
    assert!(unknown_field.status().is_client_error());

    let after = state.inner.read().await.context_mgr.get_context().player;
    assert_eq!(serde_json::to_value(&before).unwrap(), serde_json::to_value(&after).unwrap());
}

#[tokio::test]
async fn eligibility_route_is_read_only_and_requires_a_live_game() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    let post = |body: String| {
        Request::builder()
            .method("POST")
            .uri("/api/player/eligibility")
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap()
    };
    let offline = app.clone().oneshot(post(r#"{"player_id":1,"comp_index":51,"comp_uid":67}"#.into())).await.unwrap();
    assert_eq!(offline.status(), StatusCode::BAD_REQUEST);
    let long = format!(r#"{{"player_id":1,"comp_index":51,"comp_uid":67,"game_message":"{}"}}"#, "x".repeat(1001));
    assert_eq!(app.clone().oneshot(post(long)).await.unwrap().status(), StatusCode::BAD_REQUEST);
    let unknown = app.oneshot(post(r#"{"player_id":1,"comp_index":51,"comp_uid":67,"fix":true}"#.into())).await.unwrap();
    assert!(unknown.status().is_client_error());
}

#[tokio::test]
async fn staff_routes_are_read_only_strict_and_require_a_game() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    let post = |uri: &str, body: &str| {
        Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let search = app.clone().oneshot(post("/api/staff/search", r#"{"query":"guardiola"}"#)).await.unwrap();
    assert_eq!(search.status(), StatusCode::BAD_REQUEST);
    let native = app.clone().oneshot(post("/api/staff/native", r#"{"staff_id":79,"staff_uid":1120}"#)).await.unwrap();
    assert_eq!(native.status(), StatusCode::BAD_REQUEST);
    for (uri, body) in [
        ("/api/staff/native", r#"{"staff_id":79}"#),
        ("/api/staff/native", r#"{"staff_id":79,"staff_uid":1120,"attacking":20}"#),
        ("/api/staff/search", r#"{"query":"x","write":true}"#),
        ("/api/staff/update", r#"{"staff_id":79,"staff_uid":1120,"attributes":{"tactical":300},"experimental":true}"#),
        ("/api/staff/update", r#"{"staff_id":79,"staff_uid":1120,"attributes":{},"experimental":true,"force":true}"#),
    ] {
        assert!(app.clone().oneshot(post(uri, body)).await.unwrap().status().is_client_error(), "{body}");
    }
    let gated = app
        .clone()
        .oneshot(post("/api/staff/update", r#"{"staff_id":79,"staff_uid":1120,"attributes":{"tactical":10}}"#))
        .await
        .unwrap();
    assert_eq!(gated.status(), StatusCode::NOT_IMPLEMENTED, "unproven writes need an explicit opt-in");
    let offline = app
        .clone()
        .oneshot(post("/api/staff/update", r#"{"staff_id":79,"staff_uid":1120,"attributes":{"tactical":10},"experimental":true}"#))
        .await
        .unwrap();
    assert_eq!(offline.status(), StatusCode::BAD_REQUEST);
    // Open-profile lookup: needs a game, takes no fields.
    let detached = app.clone().oneshot(post("/api/staff/open", "{}")).await.unwrap();
    assert_eq!(detached.status(), StatusCode::BAD_REQUEST);
    assert!(app.clone().oneshot(post("/api/staff/open", r#"{"staff_id":1}"#)).await.unwrap().status().is_client_error());
    // The player shown in FM26: needs a game, and the body must be empty.
    assert_eq!(app.clone().oneshot(post("/api/player/open", "{}")).await.unwrap().status(), StatusCode::BAD_REQUEST);
    assert!(app.clone().oneshot(post("/api/player/open", r#"{"player_id":1}"#)).await.unwrap().status().is_client_error());
    // Information and contract: reads need a game and strict bodies; writes are always 501.
    for uri in ["/api/staff/information", "/api/staff/contract"] {
        let detached = app.clone().oneshot(post(uri, r#"{"staff_id":79,"staff_uid":1120}"#)).await.unwrap();
        assert_eq!(detached.status(), StatusCode::BAD_REQUEST, "{uri}");
        for body in [r#"{"staff_id":79}"#, r#"{"staff_id":79,"staff_uid":1120,"wage":1}"#] {
            assert!(app.clone().oneshot(post(uri, body)).await.unwrap().status().is_client_error(), "{uri} {body}");
        }
    }
    // The contract write needs the experimental opt-in, a game and a strict body.
    let no_opt_in = app.clone().oneshot(post("/api/staff/contract/update", r#"{"staff_id":79,"staff_uid":1120,"weekly_wage":5000}"#)).await.unwrap();
    assert_eq!(no_opt_in.status(), StatusCode::NOT_IMPLEMENTED);
    let detached = app.clone().oneshot(post("/api/staff/contract/update", r#"{"staff_id":79,"staff_uid":1120,"weekly_wage":5000,"experimental":true}"#)).await.unwrap();
    assert_eq!(detached.status(), StatusCode::BAD_REQUEST);
    assert!(app.clone().oneshot(post("/api/staff/contract/update", r#"{"staff_id":79,"staff_uid":1120,"club_job":1}"#)).await.unwrap().status().is_client_error());
    for uri in ["/api/staff/information/update"] {
        let write = app.clone().oneshot(post(uri, r#"{"staff_id":79,"staff_uid":1120}"#)).await.unwrap();
        assert_eq!(write.status(), StatusCode::NOT_IMPLEMENTED, "{uri}");
    }
}

async fn get_json(app: &axum::Router, uri: &str) -> (StatusCode, serde_json::Value) {
    let response = app.clone().oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
}

#[tokio::test]
async fn search_falls_back_to_registries_with_totals_and_paging() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    let (status, all) = get_json(&app, "/api/search?q=a").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all["source"], "registry");
    assert_eq!(all["index"]["state"], "idle", "offline sessions never build an index");
    let total = all["totals"]["players"].as_u64().unwrap();
    assert!(total >= 2, "demo registry needs players matching 'a'");
    assert_eq!(all["total_players"], all["totals"]["players"]);

    let (_, first) = get_json(&app, "/api/search?q=a&kind=players&limit=1").await;
    let (_, second) = get_json(&app, "/api/search?q=a&kind=players&limit=1&offset=1").await;
    assert_eq!(first["players"].as_array().unwrap().len(), 1);
    assert_ne!(first["players"][0]["id"], second["players"][0]["id"]);
    assert_eq!(first["totals"]["players"].as_u64(), Some(total));
    assert_eq!(first["totals"]["clubs"], 0, "a kind filter empties the other sections");
    assert!(first["clubs"].as_array().unwrap().is_empty());

    let (status, error) = get_json(&app, "/api/search?q=a&kind=teams").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error["message"].as_str().unwrap().contains("Unknown kind"));
}

#[tokio::test]
async fn search_answers_while_an_index_build_runs() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    {
        let mut search = state.search_write();
        search.building = true;
        search.stage = Some("scanning");
    }
    let app = create_router(state.clone());
    let (status, body) = get_json(&app, "/api/search?q=haaland").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["index"]["state"], "building");
    assert_eq!(body["source"], "registry");
    let (status, status_body) = get_json(&app, "/api/search/status").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(status_body["stage"], "scanning");
}

#[tokio::test]
async fn search_rebuild_requires_a_game() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    let response = app
        .oneshot(Request::post("/api/search/rebuild").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

fn json_post(uri: &str, body: &str) -> Request<Body> {
    Request::post(uri).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()
}

#[tokio::test]
async fn attach_rejects_a_malformed_body_and_raw_routes_stay_guarded() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    // A malformed or unknown-field body is an error, never "attach to whatever FM26 is running".
    for body in [r#"{"pid":"abc"}"#, r#"{"pid":1,"extra":true}"#, "not json"] {
        let response = app.clone().oneshot(json_post("/api/attach", body)).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body}");
    }
    let nonpositive = app.clone().oneshot(json_post("/api/attach", r#"{"pid":-5}"#)).await.unwrap();
    assert_eq!(nonpositive.status(), StatusCode::BAD_REQUEST);
    // Raw writes need a game; raw finance writes are disabled outright.
    let write = app.clone().oneshot(json_post("/api/mem/write", r#"{"address":"0x1000","type":"u8","value":1}"#)).await.unwrap();
    assert_eq!(write.status(), StatusCode::BAD_REQUEST);
    let heal = app.clone().oneshot(json_post("/api/actions/heal", r#"{"player_ptr":4096}"#)).await.unwrap();
    assert_eq!(heal.status(), StatusCode::BAD_REQUEST);
    let finances = app
        .oneshot(json_post("/api/actions/finances", r#"{"club_ptr":4096,"balance":1,"transfer_budget":1,"wage_budget":1}"#))
        .await
        .unwrap();
    assert_eq!(finances.status(), StatusCode::NOT_IMPLEMENTED);
}

#[tokio::test]
async fn invalid_entity_updates_are_client_errors_not_500() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    let (status, _) = {
        let response = app.clone().oneshot(json_post("/api/player/update", r#"{"not":"a player"}"#)).await.unwrap();
        (response.status(), ())
    };
    assert!(status.is_client_error(), "{status}");
    assert!(crate::routes::core_status(&fmlev_core::CoreError::InvalidValue("x".into())) == StatusCode::BAD_REQUEST);
    assert!(crate::routes::core_status(&fmlev_core::CoreError::PlayerNotFound(1)) == StatusCode::NOT_FOUND);
    assert!(crate::routes::core_status(&fmlev_core::CoreError::NoScanCandidates) == StatusCode::CONFLICT);
}

#[tokio::test]
async fn transfer_routes_need_a_game_and_reject_unknown_fields_without_any_opt_in() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    let bodies = [
        ("/api/player/contract/terminate", r#"{"player_id":5}"#),
        ("/api/transfer/move", r#"{"player_id":5,"target_club_id":9,"wage_gbp":5000,"expiry_year":2028}"#),
    ];
    for (uri, body) in bodies {
        // No `experimental` field is needed any more: the request reaches the game check (400 when detached).
        let detached = app.clone().oneshot(json_post(uri, body)).await.unwrap();
        assert_eq!(detached.status(), StatusCode::BAD_REQUEST, "{uri} without a game");
        // The old opt-in field is still accepted (ignored) for older clients.
        let legacy = body.replacen('{', r#"{"experimental":true,"#, 1);
        let legacy = app.clone().oneshot(json_post(uri, &legacy)).await.unwrap();
        assert_eq!(legacy.status(), StatusCode::BAD_REQUEST, "{uri} with the legacy flag");
        let unknown = app.clone().oneshot(json_post(uri, r#"{"player_id":5,"surprise":1}"#)).await.unwrap();
        assert!(unknown.status().is_client_error(), "{uri} rejects unknown fields");
    }
}

#[tokio::test]
async fn player_morale_requires_a_live_player_and_strict_identity_and_value() {
    let app = create_router(ServerState::from_inner(Arc::new(RwLock::new(offline_app_state()))));
    let url = "/api/player/morale";
    let read = app.clone().oneshot(json_post(url, r#"{"player_id":5}"#)).await.unwrap();
    assert_eq!(read.status(), StatusCode::BAD_REQUEST);
    for (body, expected) in [
        (r#"{"player_id":5,"player_uid":500,"expected":12,"value":20}"#, StatusCode::BAD_REQUEST),
        (r#"{"player_id":5,"player_uid":500,"expected":12,"value":21}"#, StatusCode::BAD_REQUEST),
        (r#"{"player_id":5,"expected":12,"value":20}"#, StatusCode::UNPROCESSABLE_ENTITY),
        (r#"{"player_id":5,"player_uid":500,"expected":12,"value":20,"extra":1}"#, StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let mut request = json_post(url, body);
        *request.method_mut() = axum::http::Method::PUT;
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), expected);
    }
}

#[tokio::test]
async fn unverified_transfer_writes_stay_unavailable_even_with_opt_in() {
    let app = create_router(ServerState::from_inner(Arc::new(RwLock::new(offline_app_state()))));
    for (uri, body) in [
        ("/api/player/loan/terminate", r#"{"player_id":5,"experimental":true}"#),
        ("/api/transfer/accelerate", r#"{"player_id":5,"instant":true,"experimental":true}"#),
        ("/api/deals/update", r#"{"deal_address":4096,"player_id":5,"fee_gbp":1000,"join_date":{"year":2026,"day":5},"experimental":true}"#),
    ] {
        let response = app.clone().oneshot(json_post(uri, body)).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{uri}");
    }
}

#[tokio::test]
async fn club_squad_space_is_read_only_strict_and_needs_a_game() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    let detached = app.clone().oneshot(json_post("/api/club/squad-space", r#"{"club_id":1094}"#)).await.unwrap();
    assert_eq!(detached.status(), StatusCode::BAD_REQUEST);
    let unknown = app.oneshot(json_post("/api/club/squad-space", r#"{"club_id":1094,"extra":1}"#)).await.unwrap();
    assert!(unknown.status().is_client_error());
}

#[tokio::test]
async fn move_refuses_missing_contract_terms_with_a_clear_message() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    let combined = app.clone().oneshot(json_post("/api/transfer/move", r#"{"player_id":5,"target_club_id":9,"wage_gbp":5000,"expiry_year":2028,"release_player_id":7}"#)).await.unwrap();
    assert_eq!(combined.status(), StatusCode::NOT_IMPLEMENTED);
    for (uri, body) in [
        ("/api/transfer/move", r#"{"player_id":5,"target_club_id":9,"experimental":true}"#),
        ("/api/transfer/move", r#"{"player_id":5,"target_club_id":9,"wage_gbp":5000,"experimental":true}"#),
    ] {
        let response = app.clone().oneshot(json_post(uri, body)).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri} {body}");
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("wage") || text.contains("target club"), "{text}");
    }
}

#[tokio::test]
async fn club_embargo_and_statement_routes_validate_and_gate_the_experimental_write() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    // Reads need a game and reject unknown fields.
    for uri in ["/api/club/embargo", "/api/club/finances/statements"] {
        let detached = app.clone().oneshot(json_post(uri, r#"{"club_id":1089}"#)).await.unwrap();
        assert_eq!(detached.status(), StatusCode::BAD_REQUEST, "{uri} without a game");
        let unknown = app.clone().oneshot(json_post(uri, r#"{"club_id":1089,"extra":1}"#)).await.unwrap();
        assert!(unknown.status().is_client_error(), "{uri} rejects unknown fields");
    }
    // The write is 501 without the opt-in, even with a valid body.
    let gated = app.clone().oneshot(json_post("/api/club/embargo/update", r#"{"club_id":1089,"age_restriction":18}"#)).await.unwrap();
    assert_eq!(gated.status(), StatusCode::NOT_IMPLEMENTED);
    // With the opt-in it reaches the game check (400 when detached).
    let opted = app.clone().oneshot(json_post("/api/club/embargo/update", r#"{"club_id":1089,"age_restriction":18,"experimental":true}"#)).await.unwrap();
    assert_eq!(opted.status(), StatusCode::BAD_REQUEST);
    // Unknown fields, also inside a date edit, are rejected.
    for body in [
        r#"{"club_id":1089,"surprise":1,"experimental":true}"#,
        r#"{"club_id":1089,"end":{"year":2027,"day":10,"extra":1},"experimental":true}"#,
    ] {
        let response = app.clone().oneshot(json_post("/api/club/embargo/update", body)).await.unwrap();
        assert!(response.status().is_client_error() && response.status() != StatusCode::NOT_IMPLEMENTED, "{body}");
    }
}

#[tokio::test]
async fn club_loan_and_sponsor_routes_are_strict_gated_and_need_a_game() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    // Reads need a game; unknown fields are rejected.
    for uri in ["/api/club/loans", "/api/club/sponsors"] {
        let detached = app.clone().oneshot(json_post(uri, r#"{"club_id":1074}"#)).await.unwrap();
        assert_eq!(detached.status(), StatusCode::BAD_REQUEST, "{uri}");
        let unknown = app.clone().oneshot(json_post(uri, r#"{"club_id":1074,"x":1}"#)).await.unwrap();
        assert!(unknown.status().is_client_error(), "{uri}");
    }
    // Writes are 501 without the opt-in (before any game check), and still strict with it.
    for (uri, body) in [
        ("/api/club/loans/update", r#"{"club_id":1074,"loan_index":0,"monthly_repayment":5}"#),
        ("/api/club/loans/update", r#"{"club_id":1074,"loan_index":0,"clear":true}"#),
        ("/api/club/sponsors/update", r#"{"club_id":1074,"sponsor_index":0,"annual_value":5}"#),
    ] {
        let gated = app.clone().oneshot(json_post(uri, body)).await.unwrap();
        assert_eq!(gated.status(), StatusCode::NOT_IMPLEMENTED, "{uri} without experimental");
        let opted = body.replacen('{', r#"{"experimental":true,"#, 1);
        let detached = app.clone().oneshot(json_post(uri, &opted)).await.unwrap();
        assert_eq!(detached.status(), StatusCode::BAD_REQUEST, "{uri} with experimental but no game");
        let unknown = body.replacen('{', r#"{"experimental":true,"surprise":1,"#, 1);
        let unknown = app.clone().oneshot(json_post(uri, &unknown)).await.unwrap();
        assert!(unknown.status().is_client_error(), "{uri} rejects unknown fields");
    }
    // Removing a loan is not an operation: there is no delete route.
    let removed = app.oneshot(json_post("/api/club/loans/remove", r#"{"club_id":1074,"loan_index":0}"#)).await.unwrap();
    assert!(removed.status() == StatusCode::NOT_FOUND || removed.status() == StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn deal_routes_are_strict_read_only_and_the_edit_is_experimental() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    // Reads need a game (400 when detached) and reject unknown fields.
    for (uri, ok_body, bad_body) in [
        ("/api/deals/club", r#"{"club_id":1089}"#, r#"{"club_id":1089,"extra":1}"#),
        ("/api/deals/player", r#"{"player_id":25145}"#, r#"{"player_id":25145,"extra":1}"#),
    ] {
        let detached = app.clone().oneshot(json_post(uri, ok_body)).await.unwrap();
        assert_eq!(detached.status(), StatusCode::BAD_REQUEST, "{uri}");
        let unknown = app.clone().oneshot(json_post(uri, bad_body)).await.unwrap();
        assert!(unknown.status().is_client_error(), "{uri}");
    }
    // The edit returns 501 without the explicit opt-in, 400 without a game, and rejects unknown fields.
    let gated = app.clone().oneshot(json_post("/api/deals/update", r#"{"deal_address":4096,"player_id":1,"fee_gbp":5}"#)).await.unwrap();
    assert_eq!(gated.status(), StatusCode::NOT_IMPLEMENTED);
    let detached = app.clone().oneshot(json_post("/api/deals/update", r#"{"deal_address":4096,"player_id":1,"fee_gbp":5,"experimental":true}"#)).await.unwrap();
    assert_eq!(detached.status(), StatusCode::BAD_REQUEST);
    for body in [
        r#"{"deal_address":4096,"player_id":1,"status":1793,"experimental":true}"#,
        r#"{"deal_address":4096,"player_id":1,"join_date":{"year":2026,"day":5,"flags":1},"experimental":true}"#,
    ] {
        let unknown = app.clone().oneshot(json_post("/api/deals/update", body)).await.unwrap();
        assert!(unknown.status().is_client_error(), "{body}");
    }
}

#[tokio::test]
async fn homegrown_routes_gate_validate_and_need_a_game() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    // Read: detached is 400, unknown fields are rejected.
    let detached = app.clone().oneshot(json_post("/api/player/homegrown", r#"{"player_id":5}"#)).await.unwrap();
    assert_eq!(detached.status(), StatusCode::BAD_REQUEST);
    let unknown = app.clone().oneshot(json_post("/api/player/homegrown", r#"{"player_id":5,"x":1}"#)).await.unwrap();
    assert!(unknown.status().is_client_error());
    // Write: 501 without the experimental flag, whatever else is in the body.
    let gated = app.clone().oneshot(json_post("/api/player/homegrown/set", r#"{"player_id":5,"club_id":9}"#)).await.unwrap();
    assert_eq!(gated.status(), StatusCode::NOT_IMPLEMENTED);
    // 400: no target, both id and current flag, non-positive id, unknown field.
    for body in [
        r#"{"player_id":5,"experimental":true}"#,
        r#"{"player_id":5,"club_id":9,"club_current":true,"experimental":true}"#,
        r#"{"player_id":5,"nation_id":0,"experimental":true}"#,
    ] {
        let response = app.clone().oneshot(json_post("/api/player/homegrown/set", body)).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body}");
    }
    let unknown = app.clone().oneshot(json_post("/api/player/homegrown/set", r#"{"player_id":5,"club_id":9,"surprise":1,"experimental":true}"#)).await.unwrap();
    assert!(unknown.status().is_client_error());
    // A valid opt-in still needs an attached game.
    let detached = app.oneshot(json_post("/api/player/homegrown/set", r#"{"player_id":5,"club_current":true,"nation_id":3,"experimental":true}"#)).await.unwrap();
    assert_eq!(detached.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn squad_tools_and_unsackable_validate_and_gate() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    // Bad bodies are refused before any game access.
    for body in [
        r#"{"club_id":0,"tool":"inspire"}"#,
        r#"{"club_id":7,"tool":"heal"}"#,
        r#"{"club_id":7,"tool":"renew"}"#,
        r#"{"club_id":7,"tool":"renew","years":11}"#,
        r#"{"club_id":7,"tool":"destroy","years":3}"#,
        r#"{"club_id":7,"tool":"inspire","extra":1}"#,
        r#"{"club_id":7,"tool":"inspire","all_squads":"yes"}"#,
    ] {
        let response = app.clone().oneshot(json_post("/api/club/squad-tool", body)).await.unwrap();
        assert!(response.status().is_client_error(), "{body}");
    }
    // A valid body without a game is a 400, not a write.
    let detached = app.clone().oneshot(json_post("/api/club/squad-tool", r#"{"club_id":7,"tool":"renew","years":3}"#)).await.unwrap();
    assert_eq!(detached.status(), StatusCode::BAD_REQUEST);
    let all_squads = app.clone().oneshot(json_post("/api/club/squad-tool", r#"{"club_id":7,"tool":"destroy","all_squads":true}"#)).await.unwrap();
    assert_eq!(all_squads.status(), StatusCode::BAD_REQUEST);
    // Unsackable: 501 without the opt-in, 400 detached with it, strict fields.
    let gated = app.clone().oneshot(json_post("/api/manager/unsackable", r#"{"enabled":true}"#)).await.unwrap();
    assert_eq!(gated.status(), StatusCode::NOT_IMPLEMENTED);
    let opted = app.clone().oneshot(json_post("/api/manager/unsackable", r#"{"enabled":true,"experimental":true}"#)).await.unwrap();
    assert_eq!(opted.status(), StatusCode::BAD_REQUEST);
    let unknown = app.oneshot(json_post("/api/manager/unsackable", r#"{"enabled":true,"experimental":true,"x":1}"#)).await.unwrap();
    assert!(unknown.status().is_client_error());
}

#[tokio::test]
async fn overlay_readiness_requires_a_matching_live_session() {
    use std::time::Duration;

    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state.clone());
    let ready = |app: axum::Router| async move {
        let response = app.oneshot(Request::get("/api/overlay/ready")
            .body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["ready"]
            .as_bool().unwrap()
    };
    {
        let mut app = state.inner.write().await;
        app.is_attached = true;
        app.game_assembly_base = Some(0x10000);
    }
    assert!(!ready(app.clone()).await);
    assert!(crate::wait_for_overlay(&state, Duration::from_millis(5)).await.is_err());

    let attach = async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        let mut app = state.inner.write().await;
        let pid = std::process::id() as i32;
        app.context_mgr.attach_pid(pid).unwrap();
        app.context_mgr.session.as_mut().unwrap().bases.game_assembly_base = app.game_assembly_base;
        app.pid = Some(pid);
    };
    let (result, ()) = tokio::join!(crate::wait_for_overlay(&state, Duration::from_secs(2)), attach);
    result.unwrap();
    assert!(ready(app).await);
}

#[tokio::test]
async fn player_freeze_validates_requests_and_can_stop_when_detached() {
    let app = create_router(ServerState::from_inner(Arc::new(RwLock::new(offline_app_state()))));
    for (body, expected) in [
        (r#"{"player_id":7,"player_uid":70,"morale":21}"#, StatusCode::BAD_REQUEST),
        (r#"{"player_id":7,"player_uid":70,"morale":10,"fitness":100}"#, StatusCode::UNPROCESSABLE_ENTITY),
        (r#"{"player_id":7,"player_uid":70,"morale":10}"#, StatusCode::BAD_REQUEST),
    ] {
        let request = Request::put("/api/player/freeze")
            .header("content-type", "application/json")
            .body(Body::from(body)).unwrap();
        assert_eq!(app.clone().oneshot(request).await.unwrap().status(), expected);
    }
    for method in ["DELETE", "GET"] {
        let request = Request::builder().method(method).uri("/api/player/freeze")
            .body(Body::empty()).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(), serde_json::json!({"active":null}));
    }
}

#[tokio::test]
async fn bulk_loan_clear_requires_opt_in_reviewed_loans_and_live_session() {
    let app = create_router(ServerState::from_inner(Arc::new(RwLock::new(offline_app_state()))));
    for (body, expected) in [
        (r#"{"club_id":7,"loan_addresses":["0x12345"]}"#, StatusCode::NOT_IMPLEMENTED),
        (r#"{"club_id":7,"loan_addresses":[],"experimental":true}"#, StatusCode::BAD_REQUEST),
        (r#"{"club_id":7,"loan_addresses":["0x12345"],"experimental":true}"#, StatusCode::BAD_REQUEST),
    ] {
        let response = app.clone().oneshot(json_post("/api/club/loans/clear", body)).await.unwrap();
        assert_eq!(response.status(), expected);
    }
}

#[tokio::test]
async fn club_registration_anytime_is_strict_and_needs_a_game() {
    let state = ServerState::from_inner(Arc::new(RwLock::new(offline_app_state())));
    let app = create_router(state);
    for body in [r#"{"club_id":7}"#, r#"{"club_id":7,"enabled":true,"x":1}"#, r#"{"club_id":"7","enabled":true}"#] {
        let response = app.clone().oneshot(json_post("/api/club/registration", body)).await.unwrap();
        assert!(response.status().is_client_error(), "{body}");
    }
    let detached = app.oneshot(json_post("/api/club/registration", r#"{"club_id":7,"enabled":true}"#)).await.unwrap();
    assert_eq!(detached.status(), StatusCode::BAD_REQUEST);
}
