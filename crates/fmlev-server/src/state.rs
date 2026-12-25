use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::RwLock;

use fmlev_core::settings::{self, DisplaySettings};
use fmlev_core::{ClubAffiliate, GameContextManager, Player};

#[derive(Clone)]
pub struct ServerState {
    pub inner: Arc<RwLock<AppState>>,
    /// Search index state. Separate from `inner` so queries never wait for a scan or a sync.
    pub search: Arc<std::sync::RwLock<SearchState>>,
    pub(crate) player_freeze: Arc<tokio::sync::Mutex<Option<Arc<crate::routes::player_freeze::PlayerFreeze>>>>,
}

impl ServerState {
    pub fn from_inner(inner: Arc<RwLock<AppState>>) -> Self {
        Self { inner, search: Arc::default(), player_freeze: Arc::default() }
    }

    pub fn search_read(&self) -> std::sync::RwLockReadGuard<'_, SearchState> {
        self.search.read().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn search_write(&self) -> std::sync::RwLockWriteGuard<'_, SearchState> {
        self.search.write().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Background search index (plan G1). `index` stays served while a rebuild runs.
#[derive(Debug, Default)]
pub struct SearchState {
    pub index: Option<fmlev_core::search_index::SearchIndex>,
    pub building: bool,
    pub stage: Option<&'static str>,
    pub error: Option<String>,
    /// PID of the last build attempt; automatic builds run once per process, rebuilds on request.
    pub attempted_pid: Option<i32>,
    /// Last time the index was spot-checked against the live process.
    pub last_checked: Option<std::time::Instant>,
    /// Raw game date when the last build started; a different date means days passed (youth intake, regens).
    pub built_game_date: Option<i64>,
    pub last_date_checked: Option<std::time::Instant>,
    pub last_build_started: Option<std::time::Instant>,
    /// Why the most recent automatic rebuild was started (shown by the status route).
    pub rebuild_reason: Option<String>,
    /// Followed player ids that already caused a rebuild without being found (e.g. a staff member), so one
    /// unindexable id cannot trigger rebuilds forever.
    pub unindexed_seen: std::collections::HashSet<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanMatch {
    pub address: String,
    pub address_val: usize,
    pub value: String,
}

pub struct AppState {
    pub pid: Option<i32>,
    pub exe_path: Option<String>,
    pub is_proton: bool,
    pub wine_prefix: Option<String>,
    pub game_assembly_base: Option<usize>,
    pub unity_player_base: Option<usize>,
    pub fm_exe_base: Option<usize>,
    pub is_attached: bool,
    pub scan_results: Vec<ScanMatch>,
    pub last_scan_type: String,

    pub context_mgr: GameContextManager,
    pub settings: DisplaySettings,
    /// Where settings persist; `None` keeps them in memory only (tests).
    pub settings_path: Option<std::path::PathBuf>,
}

impl Default for AppState {
    fn default() -> Self {
        let settings_path = settings::config_path();
        let settings = settings_path
            .as_deref()
            .and_then(|path| DisplaySettings::load_from(path).ok())
            .unwrap_or_default();
        Self {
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
            context_mgr: GameContextManager::new(),
            settings,
            settings_path,
        }
    }
}

#[derive(Serialize)]
pub struct StatusResponse {
    pub attached: bool,
    pub pid: Option<i32>,
    pub exe_path: Option<String>,
    pub is_proton: bool,
    pub wine_prefix: Option<String>,
    pub game_assembly_base: Option<String>,
    pub unity_player_base: Option<String>,
    pub fm_exe_base: Option<String>,
    pub yama_diagnostics: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachRequest {
    pub pid: Option<i32>,
}

#[derive(Deserialize)]
pub struct MemReadRequest {
    pub address: String,
    #[serde(default = "default_type")]
    pub r#type: String,
    #[serde(default = "default_size")]
    pub size: usize,
}

fn default_type() -> String {
    "bytes".to_string()
}

fn default_size() -> usize {
    64
}

#[derive(Deserialize)]
pub struct MemWriteRequest {
    pub address: String,
    pub r#type: String,
    pub value: serde_json::Value,
}

#[derive(Deserialize)]
pub struct HealRequest {
    #[serde(default)]
    pub player_ptr: usize,
    #[serde(default = "default_condition_offset")]
    pub condition_offset: usize,
    #[serde(default)]
    pub heal_squad: bool,
}

fn default_condition_offset() -> usize {
    0x20
}

#[derive(Deserialize)]
pub struct FinanceRequest {
    #[serde(default = "default_club_ptr")]
    pub club_ptr: usize,
    pub balance: i64,
    pub transfer_budget: i64,
    pub wage_budget: i32,
    #[serde(default = "default_balance_offset")]
    pub balance_offset: usize,
    #[serde(default = "default_transfer_offset")]
    pub transfer_offset: usize,
    #[serde(default = "default_wage_offset")]
    pub wage_offset: usize,
}

fn default_club_ptr() -> usize {
    0
}

fn default_balance_offset() -> usize {
    0x30
}

fn default_transfer_offset() -> usize {
    0x38
}

fn default_wage_offset() -> usize {
    0x40
}

#[derive(Deserialize)]
pub struct GodModeRequest {
    pub action: String,
    #[serde(default)]
    pub player_ptr: Option<usize>,
}

#[derive(Deserialize)]
pub struct MemScanRequest {
    pub value: String,
    #[serde(default = "default_scan_type")]
    pub r#type: String,
}

fn default_scan_type() -> String {
    "i32".to_string()
}

#[derive(Deserialize, Default)]
pub struct SearchQuery {
    #[serde(default)]
    pub q: String,
    /// all | players | staff | clubs | nations | competitions
    pub kind: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

/// `GET /api/scout`: filtered listing of indexed players or staff.
#[derive(Deserialize, Default)]
pub struct ScoutQuery {
    /// players (default) | staff
    pub kind: Option<String>,
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub club: String,
    /// Nationality substring (players only).
    #[serde(default)]
    pub nation: String,
    /// true: generated players only (heuristic, uid >= 2,000,000,000); false: exclude them.
    pub generated: Option<bool>,
    pub ca_min: Option<u8>,
    pub ca_max: Option<u8>,
    pub pa_min: Option<u8>,
    pub pa_max: Option<u8>,
    /// Age range in whole years on the game date the index was built at.
    pub age_min: Option<u8>,
    pub age_max: Option<u8>,
    /// Position key (gk, dl, dc, dr, dm, ml, mc, mr, aml, amc, amr, st, wbl, wbr).
    pub position: Option<String>,
    /// Minimum rating for `position` (1..=20, default 15).
    pub pos_min: Option<u8>,
    /// name (default) | ca | pa | age (youngest first)
    pub sort: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

/// Competition identified by index and unique id (from the live competition overview).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistrationRequest {
    pub comp_index: i32,
    pub comp_uid: i32,
    pub enabled: bool,
}

/// Register anytime on every competition a club is a proven member of.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClubRegistrationRequest {
    pub club_id: i32,
    pub enabled: bool,
}

/// `squad` true maximises every player sharing the player's squad container.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FamiliarityRequest {
    pub player_id: i32,
    #[serde(default)]
    pub squad: bool,
}

/// Raw-GBP club money; omit a field to leave it unchanged.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClubMoneyRequest {
    pub club_id: i32,
    pub balance: Option<i64>,
    pub transfer_budget: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClubNativeRequest {
    pub club_id: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClubSquadSpaceRequest {
    pub club_id: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NationNativeRequest {
    pub nation_id: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompetitionNativeRequest {
    pub competition_id: i32,
}

/// `number` 1..=99, or null/0 to clear the squad number.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SquadNumberRequest {
    pub player_id: i32,
    pub number: Option<u8>,
}

/// `years` defaults to 1 (1..=10).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContractExtendRequest {
    pub player_id: i32,
    pub years: Option<i32>,
}

/// Transfer actions create, detach or redirect game-referenced objects. `experimental` is accepted and ignored
/// (older clients sent it as an opt-in); the UI asks for confirmation instead.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContractTerminateRequest {
    pub player_id: i32,
    #[serde(default)]
    pub experimental: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoanTerminateRequest {
    pub player_id: i32,
    #[serde(default)]
    pub experimental: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerMoveRequest {
    pub player_id: i32,
    pub target_club_id: Option<i32>,
    pub target_team_address: Option<usize>,
    /// Optional transfer fee in raw GBP, moved from the buying club's balance to the selling club's.
    #[serde(default)]
    pub fee_gbp: Option<u32>,
    /// Required with the move: the weekly wage (raw GBP) and expiry year of the contract at the new club.
    #[serde(default)]
    pub wage_gbp: Option<u32>,
    #[serde(default)]
    pub expiry_year: Option<u32>,
    /// Player of the destination first team to release as a free agent when its squad list is full.
    #[serde(default)]
    pub release_player_id: Option<i32>,
    #[serde(default)]
    pub experimental: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerSignRequest {
    pub player_id: i32,
    pub target_club_id: Option<i32>,
    pub target_team_address: Option<usize>,
    pub wage_gbp: Option<u32>,
    pub expiry_year: Option<u32>,
    /// Player of the destination first team to release as a free agent when its squad list is full.
    #[serde(default)]
    pub release_player_id: Option<i32>,
    #[serde(default)]
    pub experimental: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferAccelerateRequest {
    pub player_id: i32,
    pub new_join_date: Option<u32>,
    #[serde(default)]
    pub instant: bool,
    #[serde(default)]
    pub experimental: bool,
}

/// `first_prize`/`last_prize`/`teams` identify the table by what the Rules page shows.
/// Omit `prizes` to read; provide it to write one raw-GBP amount per position.
#[derive(Deserialize)]
pub struct PrizeRequest {
    pub teams: usize,
    pub first_prize: i32,
    pub last_prize: i32,
    /// Raw-GBP slack for rounded displays (default 0 = exact).
    #[serde(default)]
    pub tolerance: i32,
    pub prizes: Option<Vec<i32>>,
}

#[derive(Deserialize)]
pub struct ContextSelectRequest {
    pub player_id: Option<i32>,
    pub club_id: Option<i32>,
    pub nation_id: Option<i32>,
    pub competition_id: Option<i32>,
    pub unpin: Option<bool>,
}

#[derive(Deserialize)]
pub struct PlayerUpdateRequest {
    #[serde(flatten)]
    pub player: Player,
    #[serde(default)]
    pub changed_fields: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct PlayerPresetRequest {
    pub preset: String,
    pub player_id: Option<i32>,
}

#[derive(Deserialize)]
pub struct ClubPresetRequest {
    pub preset: String,
    pub club_id: Option<i32>,
}

#[derive(Deserialize)]
pub struct NationPresetRequest {
    pub preset: String,
    pub nation_id: Option<i32>,
}

#[derive(Deserialize)]
pub struct CompetitionPresetRequest {
    pub preset: String,
    pub competition_id: Option<i32>,
}

#[derive(Deserialize)]
pub struct AffiliateActionRequest {
    pub club_id: i32,
    pub affiliate: Option<ClubAffiliate>,
    pub affiliate_id: Option<i32>,
}
