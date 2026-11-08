//! The game owns the loan lifecycle. This editor changes only an active loan's expiry date.
use fmlev_mem::LinuxMemoryDriver;
use serde::{Deserialize, Serialize};

use crate::native_player::NativePlayerRecord;
use crate::native_rtti::ModuleImage;
use crate::native_transfer::{
    apply_transaction, NativeEdit, ACTUAL_PLAYER_OFFSET, CONTRACT_OFFSET, CURRENT_TEAM_OFFSET,
    LOAN_OFFSET, PERSON_OFFSET,
};
use crate::search_index::GameDay;
use crate::{CoreError, GameContextManager, Result};

const LOAN_START: usize = 0x44;
const LOAN_END: usize = 0x48;
const ACTIVE_FLAGS: usize = 0x57;
const ACTIVE_LOAN: u8 = 0x40;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveLoan {
    pub parent_club_id: i32,
    pub borrowing_club_id: i32,
    pub start: GameDay,
    pub end: GameDay,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoanEndEdit {
    pub player_uid: u32,
    pub expected: ActiveLoan,
    pub end: GameDay,
}

#[derive(Serialize)]
pub struct PlayerLoan {
    pub player_id: i32,
    pub player_uid: u32,
    pub today: GameDay,
    pub loan: Option<ActiveLoan>,
}

fn invalid(reason: &str) -> CoreError {
    CoreError::InvalidValue(reason.to_owned())
}

fn date(raw: u32) -> Result<GameDay> {
    GameDay::new((raw >> 16) as u16, (raw & 0x1ff) as u16)
        .ok_or_else(|| invalid("The loan has an invalid native date"))
}

fn shorten_end(raw: u32, today: GameDay, edit: &LoanEndEdit) -> Result<u32> {
    let end = GameDay::new(edit.end.year, edit.end.day)
        .ok_or_else(|| invalid("Enter a valid new loan end date"))?;
    let old_end = date(raw)?;
    if end <= today {
        return Err(invalid("The new loan end must be after the current game date"));
    }
    if end == old_end {
        return Ok(raw);
    }
    if old_end != edit.expected.end {
        return Err(invalid("The loan end changed. Read the active loan again"));
    }
    if end > old_end {
        return Err(invalid("The new loan end must be earlier than the current loan end"));
    }
    Ok((u32::from(end.year) << 16) | (raw & 0xfe00) | u32::from(end.day))
}

fn club_id(driver: &LinuxMemoryDriver, image: &ModuleImage, team: usize) -> Result<i32> {
    if !image.is_type(driver, team, ".?AVTEAM@db@@") {
        return Err(invalid("The loan team could not be verified"));
    }
    let club = driver.read_ptr(team + 0x30)?;
    if !image.is_type(driver, club, ".?AVCLUB@db@@") {
        return Err(invalid("The loan club could not be verified"));
    }
    let id = driver.read::<i32>(club + 8)?;
    let uid = driver.read::<u32>(club + 12)?;
    if id <= 0 || uid == 0 || uid != driver.read::<u32>(club + 16)? {
        return Err(invalid("The loan club identity could not be verified"));
    }
    Ok(id)
}

fn active_loan(
    driver: &LinuxMemoryDriver, image: &ModuleImage, player: &NativePlayerRecord, today: GameDay,
) -> Result<Option<(ActiveLoan, usize, u32)>> {
    player.validate(driver)?;
    let record = player.address();
    let actual = record.checked_sub(ACTUAL_PLAYER_OFFSET).ok_or_else(|| invalid("Invalid player record"))?;
    if !image.is_type(driver, actual, ".?AVACTUAL_PLAYER@db@@") {
        return Err(invalid("Loans are unavailable for this native player type"));
    }
    let node = driver.read_ptr(record + LOAN_OFFSET)?;
    if node == 0 {
        return Ok(None);
    }
    let contract = driver.read_ptr(node)?;
    // FM26 can retain the holder with an empty contract slot after processing a return.
    if contract == 0 {
        return Ok(None);
    }
    let parent = driver.read_ptr(record + CONTRACT_OFFSET)?;
    let person = record + PERSON_OFFSET;
    if !image.is_type(driver, contract, ".?AVLOAN_CONTRACT@db@@")
        || !image.is_type(driver, parent, ".?AVFULL_CONTRACT@db@@")
        || driver.read_ptr(contract + 8)? != person
        || driver.read_ptr(parent + 8)? != person
    {
        return Err(invalid("The active and parent contract owners could not be verified"));
    }
    let borrower = driver.read_ptr(contract + 0x10)?;
    let parent_team = driver.read_ptr(parent + 0x10)?;
    if driver.read::<u8>(contract + ACTIVE_FLAGS)? != ACTIVE_LOAN {
        return Err(CoreError::Unsupported("This native loan layout is unconfirmed"));
    }
    if driver.read_ptr(contract + 0x18)? != borrower
        || driver.read_ptr(actual + CURRENT_TEAM_OFFSET)? != borrower
        || borrower == parent_team
    {
        return Err(invalid("The loan is pending or its current team could not be verified"));
    }
    let start = date(driver.read::<u32>(contract + LOAN_START)?)?;
    let raw_end = driver.read::<u32>(contract + LOAN_END)?;
    let end = date(raw_end)?;
    if start > today || end <= today {
        return Err(invalid("The loan is outside its active date range"));
    }
    let parent_club_id = club_id(driver, image, parent_team)?;
    let borrowing_club_id = club_id(driver, image, borrower)?;
    if parent_club_id == borrowing_club_id {
        return Err(invalid("The active loan must link two different clubs"));
    }
    Ok(Some((ActiveLoan { parent_club_id, borrowing_club_id, start, end }, contract + LOAN_END, raw_end)))
}

impl GameContextManager {
    pub fn player_loan(&mut self, id: i32, edit: Option<LoanEndEdit>) -> Result<PlayerLoan> {
        let player = self.verified_native_player(id)?;
        if edit.as_ref().is_some_and(|edit| edit.player_uid != player.uid) {
            return Err(invalid("Player identity changed. Read the active loan again"));
        }
        let session = self.session.as_ref().ok_or_else(|| invalid("Attach to FM26 first"))?;
        let driver = &session.driver;
        let image = ModuleImage::discover(driver)?.ok_or_else(|| invalid("game_plugin.dll is not mapped"))?;
        let today = crate::live_dump::read_game_date(session).and_then(GameDay::from_binding)
            .ok_or_else(|| invalid("The current game date is unavailable"))?;
        let current = active_loan(driver, &image, &player, today)?;
        let loan = match (current, edit) {
            (Some((mut loan, address, raw)), Some(edit)) => {
                if loan.parent_club_id != edit.expected.parent_club_id
                    || loan.borrowing_club_id != edit.expected.borrowing_club_id
                    || loan.start != edit.expected.start
                {
                    return Err(invalid("The loan identity changed. Read the active loan again"));
                }
                let next = shorten_end(raw, today, &edit)?;
                apply_transaction(driver, &[NativeEdit::new(
                    address, raw.to_le_bytes().to_vec(), next.to_le_bytes().to_vec(), "active loan end",
                )])?;
                loan.end = date(next)?;
                Some(loan)
            }
            (Some((loan, _, _)), None) => Some(loan),
            (None, None) => None,
            (None, Some(_)) => return Err(invalid("The player no longer has an active loan")),
        };
        Ok(PlayerLoan { player_id: id, player_uid: player.uid, today, loan })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_shortens_a_future_loan_end_and_preserves_flags() {
        let today = GameDay { year: 2026, day: 14 };
        let mut edit = LoanEndEdit {
            player_uid: 1,
            expected: ActiveLoan {
                parent_club_id: 1089, borrowing_club_id: 1097,
                start: GameDay { year: 2026, day: 4 }, end: GameDay { year: 2026, day: 181 },
            },
            end: GameDay { year: 2026, day: 15 },
        };
        let raw = 0x07ea32b5;
        assert_eq!(shorten_end(raw, today, &edit).unwrap(), 0x07ea320f);
        assert_eq!(shorten_end(0x07ea320f, today, &edit).unwrap(), 0x07ea320f);
        assert!(shorten_end(raw - 1, today, &edit).is_err());
        for day in [14, 182, 366] {
            edit.end.day = day;
            assert!(shorten_end(raw, today, &edit).is_err());
        }
    }
}
