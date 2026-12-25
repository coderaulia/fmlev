//! "Register anytime". Two parts, both verified in game:
//! 1. Manager flag: bit 0x100 of the dword at X + 0x404 on the human manager object, where
//!    X = first element of the vector at [game_plugin + 0x4e360f8]->+0x18. Enough for
//!    continental competitions (Champions League).
//! 2. Domestic leagues also read a per-stage rule entry: competition record (+0xb0) -> ACTUAL_COMP,
//!    [ACT+0x208] stage, [stage+0x1e0] vector object, begin/end at +0x60/+0x68, current stage index
//!    byte at ACT+0x31. Entry + 0x9a = 1 means "registration currently allowed"; entry + 0xcd is the
//!    competition type. The Registration screen shows "Registration Open" and Confirm stays enabled.
//!
//! Rule entries are per competition and rebuilt on a new season or stage change;
//! `GameContextManager::keep_registration_anytime` re-applies them then.

use fmlev_mem::{parse_process_maps, LinuxMemoryDriver};
use serde::Serialize;

use crate::error::{CoreError, Result};

pub const REGISTRATION_BIT: u32 = 0x100;
pub const SQUAD_NUMBER_BIT: u32 = 0x200;
pub const MANAGER_FLAGS_BITS: u32 = REGISTRATION_BIT | SQUAD_NUMBER_BIT;
/// "Unsackable": bit 0 of the same manager dword (the low byte at +0x404). Lead from a community tool,
/// which writes that byte to 1; NOT traced in game_plugin.dll and NOT checked in game. Only this bit is
/// changed, so the registration bits and any other flag in the byte are kept.
pub const UNSACKABLE_BIT: u32 = 0x01;
const HUMAN_FLAGS: usize = 0x404;
const HUMAN_VTABLE_RVA: usize = 0x44a_5238;
const HUMAN_LIST_RVA: usize = 0x4e3_60f8;
const GATE_BYTE: usize = 0x9a;
/// Stage rule entry dword the Registration screen session copies to session +0x380 (game_plugin.dll
/// 0x182f24cbf). The game's "can register now" check (0x182f25fe0) enforces the session deadline
/// (+0x38c) unless this dword has 0x1100 set, and only then reaches the open gate. The game sets 0x100
/// itself on Campeones Cup (0x121) and MLS (0x332). Verified 2026-12-06 (PID 4253, Persib, Asian
/// Champions League Elite): with 0x100 the Reg switches worked, a confirmed registration stayed after
/// reopening the screen, and the registered player was on the next ACL match bench. The screen's
/// "Registration Closed / Reopens in N days" banner comes from a separate window calculation
/// (0x18044c780) and is not changed.
const RULE_FLAGS: usize = 0xb4;
pub const NO_DEADLINE_RULE_BIT: u32 = 0x100;
const TYPE_BYTE: usize = 0xcd;

fn invalid(message: &str) -> CoreError {
    CoreError::InvalidValue(message.to_owned())
}

fn module_base(driver: &LinuxMemoryDriver) -> Result<usize> {
    parse_process_maps(driver.pid())?
        .iter()
        .filter(|m| m.pathname.ends_with("game_plugin.dll"))
        .map(|m| m.start)
        .min()
        .ok_or_else(|| invalid("game_plugin.dll is not mapped; attach to FM26 first"))
}

/// The human manager object, validated by its HUMAN_NON_PLAYER vftable at +0x450.
fn human_object(driver: &LinuxMemoryDriver, base: usize) -> Result<usize> {
    let list = driver.read_ptr(base + HUMAN_LIST_RVA)?;
    let begin = driver.read_ptr(list + 0x18)?;
    let human = driver.read_ptr(begin)?;
    if list <= 0x10000 || begin <= 0x10000 || human <= 0x10000 || driver.read_ptr(human + 0x450)? != base + HUMAN_VTABLE_RVA {
        return Err(invalid("Human manager object failed validation"));
    }
    Ok(human)
}

/// Competition record by index and unique id (vtable, i32 index at +8, uid twice).
fn scan_competition_record(driver: &LinuxMemoryDriver, index: i32, uid: i32) -> Result<usize> {
    let maps = parse_process_maps(driver.pid())?;
    let readonly = |p: usize| maps.iter().any(|m| m.is_readable() && !m.is_writable() && p >= m.start && p < m.end);
    let mut found = Vec::new();
    for map in maps.iter().filter(|m| m.is_rw_private()) {
        let mut start = map.start;
        while start < map.end {
            let len = (map.end - start).min(16 << 20);
            let mut buf = vec![0u8; len];
            if driver.read_bytes(start, &mut buf).is_ok() {
                for i in (8..len.saturating_sub(12)).step_by(8) {
                    let word = |at: usize| i32::from_le_bytes(buf[at..at + 4].try_into().unwrap());
                    if word(i) == index && word(i + 4) == uid && word(i + 8) == uid
                        && driver.read_ptr(start + i - 8).is_ok_and(&readonly)
                    {
                        found.push(start + i - 8);
                    }
                }
            }
            start += len;
        }
    }
    match found.as_slice() {
        [record] => Ok(*record),
        other => Err(invalid(&format!("Expected one competition record for {index}/{uid}, found {}", other.len()))),
    }
}

/// Native competition record for `index`/`uid`, cached; a cached address is reused only while its identity
/// (index, uid twice) and read-only vtable still check out.
pub fn competition_record(driver: &LinuxMemoryDriver, index: i32, uid: i32) -> Result<usize> {
    let still_valid = |address: &usize| {
        let readonly = |p: usize| parse_process_maps(driver.pid()).is_ok_and(|maps| maps.iter().any(|m| m.is_readable() && !m.is_writable() && p >= m.start && p < m.end));
        driver.read::<[i32; 3]>(*address + 8).is_ok_and(|ids| ids == [index, uid, uid]) && driver.read_ptr(*address).is_ok_and(readonly)
    };
    crate::locator_cache::cached("competition_record", driver.pid(), index.wrapping_mul(31).wrapping_add(uid), still_valid, || {
        scan_competition_record(driver, index, uid)
    })
}

/// Address of the current stage's rule entry gate byte for a competition.
fn gate_byte_address(driver: &LinuxMemoryDriver, comp: usize) -> Result<(usize, u8)> {
    let act = driver.read_ptr(comp + 0xb0)?;
    let stage = driver.read_ptr(act + 0x208)?;
    let vec_obj = driver.read_ptr(stage + 0x1e0)?;
    let (begin, end) = (driver.read_ptr(vec_obj + 0x60)?, driver.read_ptr(vec_obj + 0x68)?);
    let stage_index = driver.read::<u8>(act + 0x31)?;
    if act <= 0x10000 || stage <= 0x10000 || vec_obj <= 0x10000 || begin == 0 || begin >= end
        || (end - begin) % 8 != 0 || stage_index == 0xff || usize::from(stage_index) >= (end - begin) / 8
    {
        return Err(invalid("Competition stage rules failed validation"));
    }
    let entry = driver.read_ptr(begin + usize::from(stage_index) * 8)?;
    if entry <= 0x10000 {
        return Err(invalid("Competition stage rule entry is missing"));
    }
    let kind = driver.read::<u8>(entry + TYPE_BYTE)?;
    Ok((entry + GATE_BYTE, kind))
}

/// Read-only snapshot of the registration gates the game checks for one competition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct RegistrationGates {
    pub manager_registration_bit: bool,
    pub manager_squad_number_bit: bool,
    pub stage_gate_open: bool,
    pub competition_type: u8,
    pub max_squad_size: u8,
    /// 255 = no home-grown requirement.
    pub min_homegrown: u8,
    /// 255 = standard (no cap).
    pub max_squad_number: u8,
}

/// Reads the registration gates without changing anything.
pub fn read_registration_gates(driver: &LinuxMemoryDriver, comp_index: i32, comp_uid: i32) -> Result<RegistrationGates> {
    let base = module_base(driver)?;
    let human = human_object(driver, base)?;
    let flags = driver.read::<u32>(human + HUMAN_FLAGS)?;
    let (gate, kind) = gate_byte_address(driver, competition_record(driver, comp_index, comp_uid)?)?;
    let entry = gate - GATE_BYTE;
    Ok(RegistrationGates {
        manager_registration_bit: flags & REGISTRATION_BIT != 0,
        manager_squad_number_bit: flags & SQUAD_NUMBER_BIT != 0,
        stage_gate_open: driver.read::<u8>(gate)? != 0,
        competition_type: kind,
        max_squad_size: driver.read::<u8>(entry + 0x98)?,
        min_homegrown: driver.read::<u8>(entry + 0x99)?,
        max_squad_number: driver.read::<u8>(entry + 0x9b)?,
    })
}

/// What the game had before the first enable, so disabling restores it exactly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RegistrationOriginal {
    /// The competition's stage gate byte.
    pub gate: u8,
    /// The manager's `REGISTRATION_BIT | SQUAD_NUMBER_BIT` bits (the game or the user may already have set them).
    pub manager_bits: u32,
    /// The stage rule entry flags (+0xb4) before the first enable.
    pub rule_flags: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistrationState {
    pub manager_flag: bool,
    pub squad_number_flag: bool,
    pub competition_gate: bool,
    /// `NO_DEADLINE_RULE_BIT` is set in the stage rule flags.
    pub rule_flag: bool,
    /// Values before the first change, kept by the caller until the competition is restored.
    pub original: RegistrationOriginal,
}

/// Manager flags after an enable or disable. The two bits are shared by every competition, so disabling
/// one competition leaves them alone while another is still enabled, and otherwise restores the bits the
/// manager had before the first enable (not blindly cleared).
fn next_manager_flags(flags: u32, enabled: bool, original: RegistrationOriginal, others_enabled: bool) -> u32 {
    if enabled {
        flags | MANAGER_FLAGS_BITS
    } else if others_enabled {
        flags
    } else {
        (flags & !MANAGER_FLAGS_BITS) | (original.manager_bits & MANAGER_FLAGS_BITS)
    }
}

/// Rule flags after an enable or disable: only `NO_DEADLINE_RULE_BIT` changes, and disabling puts back
/// the value it had before the first enable.
fn next_rule_flags(flags: u32, enabled: bool, original: RegistrationOriginal) -> u32 {
    if enabled {
        flags | NO_DEADLINE_RULE_BIT
    } else {
        (flags & !NO_DEADLINE_RULE_BIT) | (original.rule_flags & NO_DEADLINE_RULE_BIT)
    }
}

/// Gate byte state and competition type of a validated competition record's current stage rule entry.
pub fn read_gate_at(driver: &LinuxMemoryDriver, comp: usize) -> Result<(bool, u8)> {
    let (gate, kind) = gate_byte_address(driver, comp)?;
    Ok((driver.read::<u8>(gate)? != 0, kind))
}

/// `[index, uid, uid]` of the validated human manager (follows its vftable at +0x450).
pub fn manager_identity(driver: &LinuxMemoryDriver) -> Result<[i32; 3]> {
    let human = human_object(driver, module_base(driver)?)?;
    let ids = driver.read::<[i32; 3]>(human + 0x458)?;
    if ids[0] <= 0 || ids[1] != ids[2] {
        return Err(invalid("Human manager identity failed validation"));
    }
    Ok(ids)
}

/// `(gate open, deadline skipped)` of the competition's current stage rule entry.
pub fn read_session_rules(driver: &LinuxMemoryDriver, comp: usize) -> Result<(bool, bool)> {
    let entry = gate_byte_address(driver, comp)?.0 - GATE_BYTE;
    Ok((driver.read::<u8>(entry + GATE_BYTE)? != 0, driver.read::<u32>(entry + RULE_FLAGS)? & NO_DEADLINE_RULE_BIT != 0))
}

/// The values to restore after the game replaced some of ours, or `None` when everything is still set.
/// A field the game did not touch keeps its saved original.
fn replaced_original(gate: u8, rules: u32, manager: u32, original: RegistrationOriginal) -> Option<RegistrationOriginal> {
    let gate_lost = gate == 0;
    let rule_lost = rules & NO_DEADLINE_RULE_BIT == 0;
    if !gate_lost && !rule_lost && manager & MANAGER_FLAGS_BITS == MANAGER_FLAGS_BITS {
        return None;
    }
    // A cleared rule bit means a rebuilt entry, so its gate is the game's own value too.
    Some(RegistrationOriginal {
        gate: if gate_lost || rule_lost { gate } else { original.gate },
        rule_flags: if rule_lost { rules } else { original.rule_flags },
        manager_bits: original.manager_bits,
    })
}

/// Checks the live rules of an enabled competition, see [`replaced_original`].
pub fn missing_rules(driver: &LinuxMemoryDriver, comp: usize, original: RegistrationOriginal) -> Result<Option<RegistrationOriginal>> {
    let entry = gate_byte_address(driver, comp)?.0 - GATE_BYTE;
    Ok(replaced_original(driver.read(entry + GATE_BYTE)?, driver.read(entry + RULE_FLAGS)?, read_manager_bits(driver)?, original))
}

/// Enables or disables registration-anytime and squad-number-anytime for the managed human and one
/// competition record the caller already validated. `original` must be the value returned when it was
/// first enabled (None on first call); `others_enabled` is true while another competition is still
/// enabled (the manager bits are shared).
pub fn set_registration_anytime_at(
    driver: &LinuxMemoryDriver,
    comp: usize,
    enabled: bool,
    original: Option<RegistrationOriginal>,
    others_enabled: bool,
) -> Result<RegistrationState> {
    let base = module_base(driver)?;
    let human = human_object(driver, base)?;
    let (gate, _kind) = gate_byte_address(driver, comp)?;
    let rules = gate - GATE_BYTE + RULE_FLAGS;
    let current_gate = driver.read::<u8>(gate)?;
    let current_rules = driver.read::<u32>(rules)?;
    let flags = driver.read::<u32>(human + HUMAN_FLAGS)?;
    if !enabled && original.is_none() {
        return Err(invalid("No saved original rule value for this competition; nothing to restore"));
    }
    let original = original.unwrap_or(RegistrationOriginal {
        gate: current_gate,
        manager_bits: flags & MANAGER_FLAGS_BITS,
        rule_flags: current_rules,
    });
    let new_flags = next_manager_flags(flags, enabled, original, others_enabled);
    let new_gate = if enabled { 1u8 } else { original.gate };
    let new_rules = next_rule_flags(current_rules, enabled, original);
    let rollback = || {
        let _ = driver.write(human + HUMAN_FLAGS, &flags);
        let _ = driver.write(gate, &current_gate);
        let _ = driver.write(rules, &current_rules);
    };
    let written = driver.write(human + HUMAN_FLAGS, &new_flags).and_then(|_| driver.write(gate, &new_gate)).and_then(|_| driver.write(rules, &new_rules));
    if let Err(error) = written {
        rollback();
        return Err(error.into());
    }
    let verified = driver.read::<u32>(human + HUMAN_FLAGS)? == new_flags && driver.read::<u8>(gate)? == new_gate && driver.read::<u32>(rules)? == new_rules;
    if !verified {
        rollback();
        return Err(invalid("Registration write readback mismatch; rolled back"));
    }
    Ok(RegistrationState {
        manager_flag: new_flags & REGISTRATION_BIT != 0,
        squad_number_flag: new_flags & SQUAD_NUMBER_BIT != 0,
        competition_gate: new_gate != 0,
        rule_flag: new_rules & NO_DEADLINE_RULE_BIT != 0,
        original,
    })
}

/// Toggles the squad-number-anytime manager flag (bit 0x200 at manager + 0x404)
/// with transactional readback verification and rollback on failure.
pub fn set_squad_number_anytime(
    driver: &LinuxMemoryDriver,
    enabled: bool,
) -> Result<bool> {
    let base = module_base(driver)?;
    let human = human_object(driver, base)?;
    let flags = driver.read::<u32>(human + HUMAN_FLAGS)?;
    let new_flags = if enabled {
        flags | SQUAD_NUMBER_BIT
    } else {
        flags & !SQUAD_NUMBER_BIT
    };
    if new_flags == flags {
        return Ok(new_flags & SQUAD_NUMBER_BIT != 0);
    }
    driver.write(human + HUMAN_FLAGS, &new_flags)?;
    if driver.read::<u32>(human + HUMAN_FLAGS)? != new_flags {
        let _ = driver.write(human + HUMAN_FLAGS, &flags);
        return Err(invalid("Squad number flag readback mismatch; rolled back"));
    }
    Ok(new_flags & SQUAD_NUMBER_BIT != 0)
}

/// Registration screen sessions (`SQUAD_SELECTION_EDIT_SESSION`, one per team and competition) copy the
/// stage rule entry bytes +0x90..+0x9f into +0x358..+0x367 when built (game_plugin.dll 0x182f24634) and
/// only refresh them at points the game chooses (0x182f24a70), so the screen keeps its cached gate at
/// +0x362. Writing the stage gate alone leaves an open screen "Registration Closed"; the cached copy must
/// follow. Verified on PID 6091 (2026-11-20): Persib's Indonesian Super League session +0x362 0 -> 1
/// turned the screen from "Registration Closed" to open.
const SESSION_TYPE: &str = ".?AVSQUAD_SELECTION_EDIT_SESSION@@";
const SESSION_MANAGER: usize = 0x8;
const SESSION_GATE: usize = 0x362;
const SESSION_TEAM: usize = 0x368;
const SESSION_COMP: usize = 0x370;
const SESSION_RULE_FLAGS: usize = 0x380;

/// A registration screen session of the human manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistrationSession {
    pub address: usize,
    pub team: usize,
    pub comp: usize,
}

/// Every registration session owned by the validated human manager (vtable by RTTI, manager back-pointer).
pub fn human_registration_sessions(driver: &LinuxMemoryDriver) -> Result<Vec<RegistrationSession>> {
    let image = crate::native_rtti::ModuleImage::discover(driver)?.ok_or_else(|| invalid("game_plugin.dll is not mapped; attach to FM26 first"))?;
    let human = human_object(driver, image.base)?;
    let vtable = image.find_vtable(driver, SESSION_TYPE)?;
    let mut sessions = Vec::new();
    for map in parse_process_maps(driver.pid())?.iter().filter(|m| m.is_rw_private()) {
        let mut start = map.start;
        while start < map.end {
            let len = (map.end - start).min(16 << 20);
            let mut buf = vec![0u8; len];
            if driver.read_bytes(start, &mut buf).is_ok() {
                for i in (0..len.saturating_sub(7)).step_by(8) {
                    if usize::from_le_bytes(buf[i..i + 8].try_into().unwrap()) != vtable {
                        continue;
                    }
                    let address = start + i;
                    if driver.read_ptr(address + SESSION_MANAGER).ok() != Some(human) {
                        continue;
                    }
                    let (Ok(team), Ok(comp)) = (driver.read_ptr(address + SESSION_TEAM), driver.read_ptr(address + SESSION_COMP)) else { continue };
                    if team > 0x10000 && comp > 0x10000 {
                        sessions.push(RegistrationSession { address, team, comp });
                    }
                }
            }
            start += len;
        }
    }
    Ok(sessions)
}

/// Brings an open Registration screen session in line with its stage rules: the cached gate (+0x362)
/// and `NO_DEADLINE_RULE_BIT` of the copied rule flags (+0x380), in one write with readback and
/// rollback. Returns the previous `(gate, rule flags)`.
pub fn set_session_gate(driver: &LinuxMemoryDriver, session: &RegistrationSession, open: bool, no_deadline: bool) -> Result<(u8, u32)> {
    if driver.read_ptr(session.address + SESSION_TEAM)? != session.team || driver.read_ptr(session.address + SESSION_COMP)? != session.comp {
        return Err(invalid("Registration session changed; reopen the Registration screen and retry"));
    }
    let (gate_at, rules_at) = (session.address + SESSION_GATE, session.address + SESSION_RULE_FLAGS);
    let before = (driver.read::<u8>(gate_at)?, driver.read::<u32>(rules_at)?);
    let after = (u8::from(open), if no_deadline { before.1 | NO_DEADLINE_RULE_BIT } else { before.1 & !NO_DEADLINE_RULE_BIT });
    if before == after {
        return Ok(before);
    }
    let written = driver.write(gate_at, &after.0).and_then(|_| driver.write(rules_at, &after.1));
    if written.is_err() || driver.read::<u8>(gate_at)? != after.0 || driver.read::<u32>(rules_at)? != after.1 {
        let _ = driver.write(gate_at, &before.0);
        let _ = driver.write(rules_at, &before.1);
        return Err(invalid("Registration session readback mismatch; rolled back"));
    }
    Ok(before)
}

/// The validated human manager's flag dword at +0x404 (read-only).
pub fn read_manager_bits(driver: &LinuxMemoryDriver) -> Result<u32> {
    let human = human_object(driver, module_base(driver)?)?;
    Ok(driver.read::<u32>(human + HUMAN_FLAGS)?)
}

fn unsackable_flags(flags: u32, enabled: bool) -> u32 {
    if enabled { flags | UNSACKABLE_BIT } else { flags & !UNSACKABLE_BIT }
}

/// Reads the candidate unsackable bit of the validated human manager object. Read-only.
pub fn read_unsackable(driver: &LinuxMemoryDriver) -> Result<bool> {
    let human = human_object(driver, module_base(driver)?)?;
    Ok(driver.read::<u32>(human + HUMAN_FLAGS)? & UNSACKABLE_BIT != 0)
}

/// EXPERIMENTAL: sets or clears the candidate unsackable bit (readback, rollback). Returns the new state.
pub fn set_unsackable(driver: &LinuxMemoryDriver, enabled: bool) -> Result<bool> {
    let human = human_object(driver, module_base(driver)?)?;
    let flags = driver.read::<u32>(human + HUMAN_FLAGS)?;
    let new_flags = unsackable_flags(flags, enabled);
    if new_flags != flags {
        driver.write(human + HUMAN_FLAGS, &new_flags)?;
        if driver.read::<u32>(human + HUMAN_FLAGS)? != new_flags {
            let _ = driver.write(human + HUMAN_FLAGS, &flags);
            return Err(invalid("Unsackable flag readback mismatch; rolled back"));
        }
    }
    Ok(new_flags & UNSACKABLE_BIT != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsackable_changes_only_its_own_bit() {
        assert_eq!(unsackable_flags(0x300, true), 0x301);
        assert_eq!(unsackable_flags(0x3ff, false), 0x3fe);
        assert_eq!(unsackable_flags(0x301, true), 0x301);
        assert_eq!(UNSACKABLE_BIT & MANAGER_FLAGS_BITS, 0);
    }

    #[test]
    fn registration_bits_and_state_flags() {
        assert_eq!(REGISTRATION_BIT, 0x100);
        assert_eq!(SQUAD_NUMBER_BIT, 0x200);
        assert_eq!(MANAGER_FLAGS_BITS, 0x300);
    }

    fn original(manager_bits: u32) -> RegistrationOriginal {
        RegistrationOriginal { gate: 0, manager_bits, rule_flags: 0 }
    }

    #[test]
    fn enabling_sets_both_manager_bits_and_keeps_the_rest() {
        assert_eq!(next_manager_flags(0x0000_0401, true, original(0), false), 0x0000_0701);
    }

    #[test]
    fn disabling_restores_the_original_manager_bits_not_a_blind_clear() {
        // The manager already had the registration bit before the first enable: it must still be set after.
        assert_eq!(next_manager_flags(0x0000_0701, false, original(REGISTRATION_BIT), false), 0x0000_0501);
        // Nothing was set before: both bits are cleared and unrelated bits stay.
        assert_eq!(next_manager_flags(0x8000_0701, false, original(0), false), 0x8000_0401);
        // Garbage outside the two bits in the saved value never leaks back in.
        assert_eq!(next_manager_flags(0x0000_0701, false, original(0xffff_ffff), false), 0x0000_0701);
    }

    #[test]
    fn lost_rules_are_noticed_and_the_games_new_values_become_the_originals() {
        let saved = RegistrationOriginal { gate: 0, manager_bits: 0x100, rule_flags: 0x20 };
        assert_eq!(replaced_original(1, 0x120, 0x300, saved), None);
        // Window closed on the same entry: only the gate was rewritten.
        assert_eq!(replaced_original(0, 0x120, 0x300, RegistrationOriginal { gate: 1, ..saved }), Some(saved));
        // Rebuilt entry with an open gate and no flags.
        assert_eq!(replaced_original(1, 0, 0x300, saved), Some(RegistrationOriginal { gate: 1, manager_bits: 0x100, rule_flags: 0 }));
        // Only the manager bits went missing.
        assert_eq!(replaced_original(1, 0x120, 0, saved), Some(saved));
    }

    #[test]
    fn disabling_one_competition_keeps_the_shared_bits_while_another_is_enabled() {
        assert_eq!(next_manager_flags(0x0000_0701, false, original(0), true), 0x0000_0701);
    }

    #[test]
    fn rule_flags_change_only_the_no_deadline_bit_and_restore_its_original_value() {
        let unset = RegistrationOriginal { gate: 0, manager_bits: 0, rule_flags: 0x0034 };
        assert_eq!(next_rule_flags(0x0034, true, unset), 0x0134);
        assert_eq!(next_rule_flags(0x0134, false, unset), 0x0034);
        // A competition the game already runs without a deadline keeps the bit on restore.
        let set = RegistrationOriginal { gate: 1, manager_bits: 0, rule_flags: 0x0332 };
        assert_eq!(next_rule_flags(0x0332, true, set), 0x0332);
        assert_eq!(next_rule_flags(0x0332, false, set), 0x0332);
    }
}
