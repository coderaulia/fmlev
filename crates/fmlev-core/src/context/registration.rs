//! Live "register anytime" (see native_registration.rs).
use crate::error::{CoreError, Result};
use crate::native_registration::{set_registration_anytime, RegistrationState};
use super::GameContextManager;

impl GameContextManager {
    /// Allows (or restores) squad registration outside the window for the managed human and one
    /// competition, identified by its index and unique id.
    pub fn set_registration_anytime(&mut self, comp_index: i32, comp_uid: i32, enabled: bool) -> Result<RegistrationState> {
        let session = self.session.as_ref().filter(|s| s.bases.game_assembly_base.is_some())
            .ok_or_else(|| CoreError::InvalidValue("Attach to FM26 first".into()))?;
        let key = (comp_index, comp_uid);
        let original = self.registration_gates.get(&key).copied();
        let others_enabled = self.registration_gates.keys().any(|other| *other != key);
        let state = set_registration_anytime(&session.driver, comp_index, comp_uid, enabled, original, others_enabled)?;
        if enabled {
            self.registration_gates.insert(key, state.original);
        } else {
            self.registration_gates.remove(&(comp_index, comp_uid));
        }
        Ok(state)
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
        use crate::native_registration::{read_gate_at, set_registration_anytime_at};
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
                let original = self.registration_gates.get(&key).copied();
                let others_enabled = self.registration_gates.keys().any(|other| *other != key);
                match set_registration_anytime_at(&driver, entry.competition.address, enabled, original, others_enabled) {
                    Ok(state) => {
                        if enabled {
                            self.registration_gates.insert(key, state.original);
                        } else {
                            self.registration_gates.remove(&key);
                        }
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
