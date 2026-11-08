//! Existing active loan-move promises, matched to the current manager's Promises screen.
use fmlev_mem::LinuxMemoryDriver;
use serde::{Deserialize, Serialize};

use crate::live_dump::{read_active_promises, ActivePromiseBinding};
use crate::native_player::NativePlayerRecord;
use crate::native_rtti::ModuleImage;
use crate::native_transfer::{
    apply_transaction, NativeEdit, ACTUAL_PLAYER_OFFSET, CONTRACT_OFFSET, PERSON_OFFSET,
};
use crate::search_index::GameDay;
use crate::{CoreError, GameContextManager, Result};

const PERSON: usize = 0x20;
const END: usize = 0x3c;

pub struct PromiseScope {
    driver: LinuxMemoryDriver,
    image: ModuleImage,
    player: NativePlayerRecord,
    team: usize,
    today: GameDay,
    bindings: Vec<ActivePromiseBinding>,
}

#[derive(Serialize)]
pub struct ActivePromise {
    pub address: usize,
    pub manager_id: i32,
    pub title: String,
    pub start: GameDay,
    pub end: GameDay,
}

#[derive(Serialize)]
pub struct PlayerPromises {
    pub player_id: i32,
    pub player_uid: u32,
    pub promises: Vec<ActivePromise>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtendPromise {
    pub player_id: i32,
    pub player_uid: u32,
    pub address: usize,
    pub manager_id: i32,
    pub start: GameDay,
    pub expected_end: GameDay,
    pub end: GameDay,
}

fn invalid(reason: &str) -> CoreError {
    CoreError::InvalidValue(reason.to_owned())
}

fn packed_day(raw: u32) -> Option<GameDay> {
    GameDay::new((raw >> 16) as u16, (raw & 0x1ff) as u16)
}

fn extended_deadline(raw: u32, today: GameDay, edit: &ExtendPromise) -> Result<u32> {
    let end = GameDay::new(edit.end.year, edit.end.day)
        .ok_or_else(|| invalid("Enter a valid new promise deadline"))?;
    if edit.expected_end <= today || end <= edit.expected_end {
        return Err(invalid("Extend an active promise to a date after its current deadline"));
    }
    let old = packed_day(raw);
    if old == Some(end) {
        return Ok(raw);
    }
    if old != Some(edit.expected_end) {
        return Err(invalid("The promise deadline changed. Reopen Promises and read it again"));
    }
    Ok((u32::from(end.year) << 16) | (raw & 0xfe00) | u32::from(end.day))
}

impl PromiseScope {
    fn candidate(&self, address: usize, binding: &ActivePromiseBinding) -> Option<u32> {
        let d = &self.driver;
        if address < 0x10000 || address > 0x7fff_ffff_ff9f || address % 8 != 0 {
            return None;
        }
        let mut bytes = [0; 0x50];
        if d.read_bytes(address, &mut bytes).ok()? != bytes.len() {
            return None;
        }
        let word = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        let ptr = |offset| usize::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
        if word(0) != 3 || word(4) != 2
            || ptr(PERSON) != self.player.address() + PERSON_OFFSET
            || ptr(0x28) != self.team || ptr(0x30) != self.team
            || packed_day(word(0x38)) != Some(binding.start)
            || word(0x40) != u32::MAX || word(0x44) != u32::MAX
            || word(0x48) != 0 || word(0x4c) != 0x0019ffff
        {
            return None;
        }
        let manager = ptr(0x18);
        if !self.image.is_type(d, manager, ".?AVHUMAN_NON_PLAYER@db@@")
            || d.read::<i32>(manager + 8).ok()? != binding.manager_id
        {
            return None;
        }
        let uid = d.read::<u32>(manager + 12).ok()?;
        (uid != 0 && uid == d.read::<u32>(manager + 16).ok()?).then(|| word(END))
    }

    pub fn read(self) -> Result<PlayerPromises> {
        let mut promises = Vec::new();
        if !self.bindings.is_empty() {
            let refs = self.driver.scan_value(self.player.address() + PERSON_OFFSET)?;
            self.player.validate(&self.driver)?;
            for binding in &self.bindings {
                let mut matching = refs.iter().filter_map(|slot| {
                    let address = slot.checked_sub(PERSON)?;
                    let raw = self.candidate(address, binding)?;
                    (packed_day(raw) == Some(binding.end)).then_some(address)
                });
                if let (Some(address), None) = (matching.next(), matching.next()) {
                    promises.push(ActivePromise {
                        address, manager_id: binding.manager_id, title: binding.title.clone(),
                        start: binding.start, end: binding.end,
                    });
                }
            }
        }
        Ok(PlayerPromises { player_id: self.player.index(), player_uid: self.player.uid, promises })
    }

    pub fn extend(self, edit: &ExtendPromise) -> Result<ActivePromise> {
        self.player.validate(&self.driver)?;
        if edit.player_uid != self.player.uid {
            return Err(invalid("Player identity changed. Read the promise again"));
        }
        let mut matches = self.bindings.iter().filter(|binding| {
            binding.manager_id == edit.manager_id && binding.start == edit.start
                && (binding.end == edit.expected_end || binding.end == edit.end)
        });
        let (Some(binding), None) = (matches.next(), matches.next()) else {
            return Err(invalid("Open the current Promises screen and read one matching active promise"));
        };
        let raw = self.candidate(edit.address, binding)
            .ok_or_else(|| invalid("The active native promise could not be verified"))?;
        let next = extended_deadline(raw, self.today, edit)?;
        apply_transaction(&self.driver, &[NativeEdit::new(
            edit.address + END, raw.to_le_bytes().to_vec(), next.to_le_bytes().to_vec(), "active promise deadline",
        )])?;
        Ok(ActivePromise {
            address: edit.address, manager_id: binding.manager_id, title: binding.title.clone(),
            start: binding.start, end: edit.end,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadline_extension_keeps_flags_and_rejects_a_stale_or_earlier_date() {
        let today = GameDay { year: 2026, day: 14 };
        let mut edit = ExtendPromise {
            player_id: 43659, player_uid: 2000300093, address: 0x20000, manager_id: 94042,
            start: GameDay { year: 2025, day: 364 },
            expected_end: GameDay { year: 2026, day: 245 },
            end: GameDay { year: 2026, day: 252 },
        };
        assert_eq!(extended_deadline(0x07ea16f5, today, &edit).unwrap(), 0x07ea16fc);
        assert_eq!(extended_deadline(0x07ea16fc, today, &edit).unwrap(), 0x07ea16fc);
        assert!(extended_deadline(0x07ea16f6, today, &edit).is_err());
        edit.end.day = 244;
        assert!(extended_deadline(0x07ea16f5, today, &edit).is_err());
    }
}

impl GameContextManager {
    pub fn player_promise_scope(&mut self, id: i32) -> Result<PromiseScope> {
        let player = self.verified_native_player(id)?;
        let session = self.session.as_ref().ok_or_else(|| invalid("Attach to FM26 first"))?;
        let driver = session.driver;
        let image = ModuleImage::discover(&driver)?.ok_or_else(|| invalid("game_plugin.dll is not mapped"))?;
        player.validate(&driver)?;
        let record = player.address();
        let actual = record.checked_sub(ACTUAL_PLAYER_OFFSET).ok_or_else(|| invalid("Invalid player record"))?;
        if !image.is_type(&driver, actual, ".?AVACTUAL_PLAYER@db@@") {
            return Err(invalid("Promises are unavailable for this player type"));
        }
        let parent = driver.read_ptr(record + CONTRACT_OFFSET)?;
        if !image.is_type(&driver, parent, ".?AVFULL_CONTRACT@db@@")
            || driver.read_ptr(parent + 8)? != record + PERSON_OFFSET
        {
            return Err(invalid("The player's parent contract could not be verified"));
        }
        let team = driver.read_ptr(parent + 0x10)?;
        if !image.is_type(&driver, team, ".?AVTEAM@db@@") {
            return Err(invalid("The player's team could not be verified"));
        }
        let today = crate::live_dump::read_game_date(session).and_then(GameDay::from_binding)
            .ok_or_else(|| invalid("The current game date is unavailable"))?;
        let mut bindings = read_active_promises(session)
            .ok_or_else(|| invalid("Open Squad → Promises in FM26 to read the manager's active promises"))?;
        bindings.retain(|p| p.player_id == id && p.start <= today && p.end > today);
        Ok(PromiseScope { driver, image, player, team, today, bindings })
    }
}
