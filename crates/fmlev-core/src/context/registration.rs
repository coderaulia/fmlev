//! Live "register anytime" (see native_registration.rs).
use crate::error::{CoreError, Result};
use crate::native_registration::{
    competition_record, human_registration_sessions, manager_identity, missing_rules, read_session_rules, set_registration_anytime_at,
    set_session_gate, RegistrationOriginal, RegistrationState,
};
use super::GameContextManager;
use fmlev_mem::LinuxMemoryDriver;

/// A competition FMLE keeps open, with what is needed to restore it and to notice a rebuilt rule entry.
#[derive(Clone, Copy, Debug)]
pub struct EnabledRegistration {
    pub original: RegistrationOriginal,
    comp: usize,
    pid: i32,
    /// `[index, uid, uid]` of the human manager it was enabled for.
    manager: [i32; 3],
    /// Set after a failed search for a moved record, so the memory scan is not repeated on every tick.
    rescan_after: Option<std::time::Instant>,
}

impl EnabledRegistration {
    fn new(driver: &LinuxMemoryDriver, comp: usize, original: RegistrationOriginal) -> Result<Self> {
        Ok(Self { original, comp, pid: driver.pid(), manager: manager_identity(driver)?, rescan_after: None })
    }
}

/// Copies the current stage rules of `comps` into the Registration screen sessions the game has open.
/// Scans memory, so call it without holding the state lock. Returns the number of sessions in sync.
pub fn sync_registration_sessions(driver: &LinuxMemoryDriver, comps: &[usize]) -> Result<usize> {
    let mut synced = 0;
    for session in human_registration_sessions(driver)?.iter().filter(|s| comps.contains(&s.comp)) {
        let (open, no_deadline) = read_session_rules(driver, session.comp)?;
        set_session_gate(driver, session, open, no_deadline)?;
        synced += 1;
    }
    Ok(synced)
}

impl GameContextManager {
    /// Allows (or restores) squad registration outside the window for the managed human and one
    /// competition, identified by its index and unique id.
    pub fn set_registration_anytime(&mut self, comp_index: i32, comp_uid: i32, enabled: bool) -> Result<RegistrationState> {
        let driver = self.session.as_ref().filter(|s| s.bases.game_assembly_base.is_some())
            .map(|s| s.driver).ok_or_else(|| CoreError::InvalidValue("Attach to FM26 first".into()))?;
        let comp = competition_record(&driver, comp_index, comp_uid)?;
        self.apply_registration(&driver, (comp_index, comp_uid), comp, enabled)
    }

    fn apply_registration(&mut self, driver: &LinuxMemoryDriver, key: (i32, i32), comp: usize, enabled: bool) -> Result<RegistrationState> {
        let original = self.registration_gates.get(&key).map(|e| e.original);
        let others_enabled = self.registration_gates.keys().any(|other| *other != key);
        // Everything that can fail is read before the write, so a write is never left untracked.
        let mut entry = EnabledRegistration::new(driver, comp, original.unwrap_or_default())?;
        let state = set_registration_anytime_at(driver, comp, enabled, original, others_enabled)?;
        if enabled {
            entry.original = state.original;
            self.registration_gates.insert(key, entry);
        } else {
            self.registration_gates.remove(&key);
        }
        Ok(state)
    }

    /// Re-applies "register anytime" where FM26 dropped it (it rebuilds the rules on a new stage or season
    /// and closes gates with the window). Only cheap reads, so it can run on a timer under the state lock.
    /// Entries of another process or another manager's save are forgotten. Returns the re-opened competitions.
    pub fn keep_registration_anytime(&mut self) -> Vec<usize> {
        let Some(driver) = self.session.as_ref().filter(|s| s.bases.game_assembly_base.is_some()).map(|s| s.driver) else { return Vec::new() };
        if self.registration_gates.is_empty() {
            return Vec::new();
        }
        let pid = driver.pid();
        self.registration_gates.retain(|_, e| e.pid == pid);
        // Unreadable while a save loads: try again on the next tick.
        let Ok(manager) = manager_identity(&driver) else { return Vec::new() };
        self.registration_gates.retain(|_, e| e.manager == manager);
        let mut reopened = Vec::new();
        for (key, entry) in &mut self.registration_gates {
            if !driver.read::<[i32; 3]>(entry.comp + 8).is_ok_and(|ids| ids == [key.0, key.1, key.1]) {
                // The record moved (same career loaded again).
                if entry.rescan_after.is_some_and(|at| std::time::Instant::now() < at) {
                    continue;
                }
                match competition_record(&driver, key.0, key.1) {
                    Ok(comp) => (entry.comp, entry.rescan_after) = (comp, None),
                    Err(_) => {
                        entry.rescan_after = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
                        continue;
                    }
                }
            }
            // Whatever the game wrote over our values is the new value to restore later.
            let Ok(Some(original)) = missing_rules(&driver, entry.comp, entry.original) else { continue };
            if set_registration_anytime_at(&driver, entry.comp, true, Some(original), true).is_ok() {
                entry.original = original;
                reopened.push(entry.comp);
            }
        }
        reopened
    }
}

impl GameContextManager {
    /// Read-only registration gates for one competition (no writes).
    pub fn read_registration_gates(&self, comp_index: i32, comp_uid: i32) -> Result<crate::native_registration::RegistrationGates> {
        let session = self.session.as_ref().filter(|s| s.bases.game_assembly_base.is_some())
            .ok_or_else(|| CoreError::InvalidValue("Attach to FM26 first".into()))?;
        crate::native_registration::read_registration_gates(&session.driver, comp_index, comp_uid)
    }
}

/// Result for one competition of a club-wide "register anytime" change.
#[derive(Clone, Debug, serde::Serialize)]
pub struct ClubRegistrationEntry {
    #[serde(flatten)]
    pub competition: crate::native_club_competitions::ClubCompetition,
    /// Stage gate before and after (`None` when the competition has no active stage rule entry).
    pub gate_before: Option<bool>,
    pub gate_after: Option<bool>,
    pub competition_type: Option<u8>,
    /// "opened", "restored", "kept", "skipped".
    pub action: &'static str,
    pub reason: Option<String>,
    /// Registration screen sessions whose cached gate now matches the stage gate.
    pub sessions_updated: usize,
    /// The stage rules skip the registration deadline (`NO_DEADLINE_RULE_BIT`) after this change.
    pub no_deadline_rule: Option<bool>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct ClubRegistrationReport {
    pub club_id: i32,
    pub enabled: bool,
    pub manager_flag: bool,
    pub squad_number_flag: bool,
    pub changed: usize,
    pub competitions: Vec<ClubRegistrationEntry>,
    /// Why registration screen sessions could not be read (the screen may then keep its old state).
    pub session_note: Option<String>,
}

impl GameContextManager {
    /// Allows (or restores) registration anytime for every competition the club is a proven member of
    /// (league table row or the team's current-league pointer). Linked but unproven competitions are
    /// reported and left alone; the shared manager bits cover continental competitions.
    pub fn set_club_registration_anytime(&mut self, club_id: i32, enabled: bool) -> Result<ClubRegistrationReport> {
        use crate::native_registration::read_gate_at;
        let driver = self.session.as_ref().filter(|s| s.bases.game_assembly_base.is_some())
            .map(|s| s.driver).ok_or_else(|| CoreError::InvalidValue("Attach to FM26 first".into()))?;
        if club_id <= 0 {
            return Err(CoreError::InvalidValue("Select a club first".into()));
        }
        let club = crate::native_club::NativeClubRecord::discover(&driver, club_id)?;
        club.validate(&driver)?;
        let mut competitions = crate::native_club_competitions::club_competitions(&driver, club.club)?;
        let (sessions, session_note) = match crate::native_registration::human_registration_sessions(&driver) {
            Ok(sessions) => (sessions, None),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        let club_sessions: Vec<_> = sessions.into_iter().filter(|s| driver.read_ptr(s.team + 0x30).ok() == Some(club.club)).collect();
        let pairs: Vec<(usize, usize)> = club_sessions.iter().map(|s| (s.team, s.comp)).collect();
        crate::native_club_competitions::merge_session_competitions(&driver, club.club, &pairs, &mut competitions)?;
        let mut entries = Vec::new();
        let mut last_state = None;
        for competition in competitions {
            let key = (competition.comp_index, competition.comp_uid);
            let gate = read_gate_at(&driver, competition.address);
            let (gate_before, competition_type) = match &gate {
                Ok((open, kind)) => (Some(*open), Some(*kind)),
                Err(_) => (None, None),
            };
            let mut entry = ClubRegistrationEntry { competition, gate_before, gate_after: gate_before, competition_type, action: "skipped", reason: None, sessions_updated: 0, no_deadline_rule: None };
            if let Err(error) = &gate {
                entry.reason = Some(format!("No active stage rule entry: {error}"));
            } else if !entry.competition.confirmed {
                entry.reason = Some("Linked to the club but membership is not proven; not changed".into());
            } else if !enabled && !self.registration_gates.contains_key(&key) {
                entry.action = "kept";
                entry.reason = Some("Not enabled by FMLE in this session; nothing to restore".into());
            } else {
                match self.apply_registration(&driver, key, entry.competition.address, enabled) {
                    Ok(state) => {
                        entry.gate_after = Some(state.competition_gate);
                        entry.no_deadline_rule = Some(state.rule_flag);
                        for session in club_sessions.iter().filter(|s| s.comp == entry.competition.address) {
                            match crate::native_registration::set_session_gate(&driver, session, state.competition_gate, state.rule_flag) {
                                Ok(_) => entry.sessions_updated += 1,
                                Err(error) => entry.reason = Some(format!("Registration screen session not updated: {error}")),
                            }
                        }
                        let rule_was_set = state.original.rule_flags & crate::native_registration::NO_DEADLINE_RULE_BIT != 0;
                        entry.action = if !enabled { "restored" } else if gate_before == Some(true) && rule_was_set { "kept" } else { "opened" };
                        last_state = Some(state);
                    }
                    Err(error) => entry.reason = Some(error.to_string()),
                }
            }
            entries.push(entry);
        }
        let flags = match last_state {
            Some(state) => (state.manager_flag, state.squad_number_flag),
            None if enabled => {
                return Err(CoreError::InvalidValue(format!(
                    "No competition of club {club_id} could be opened: {}",
                    entries.iter().map(|e| format!("{} ({})", e.competition.name.as_deref().unwrap_or("?"), e.reason.as_deref().unwrap_or(""))).collect::<Vec<_>>().join("; ")
                )))
            }
            None => {
                let gates = crate::native_registration::read_manager_bits(&driver)?;
                (gates & crate::native_registration::REGISTRATION_BIT != 0, gates & crate::native_registration::SQUAD_NUMBER_BIT != 0)
            }
        };
        let changed = entries.iter().filter(|e| e.action == "opened" || e.action == "restored").count();
        Ok(ClubRegistrationReport { club_id, enabled, manager_flag: flags.0, squad_number_flag: flags.1, changed, competitions: entries, session_note })
    }
}
