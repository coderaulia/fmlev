//! Injuries, fitness and unhappiness of a player.
//!
//! The layouts come from the game's own routines in `game_plugin.dll` (build 0x6a229e8a):
//! - `PLAYER_REMOVE_ALL_INJURIES_ACTION` (worker 0x18275fae0): the injury list is the vector block at
//!   ACTUAL_PLAYER + 0xf8. The routine empties it, then sets +0x25c and +0x258 to 10000 and +0x25a
//!   (jadedness) to -500.
//! - `PLAYER_REMOVE_ALL_UNHAPPINESS_ACTION` (worker 0x18275fcf0): every happiness event of the player's
//!   contracts that has no end date gets today's date as its end date. Nothing is freed or resized.
//!
//! The older note that called record + 0x248 the "injury vector" was wrong: that is the previous club
//! pointer, and +0x18/+0x20 on it is that club's team list.
//!
//! Unhappiness is written exactly as the game does it. Injuries are not: emptying the list by hand would
//! leak game-owned objects, so the recovery length is shortened instead and the game discharges the player
//! itself on the next day. All 2,258 injuries of a live save satisfied `days since start < total days`,
//! and 161 of them were in the "recovers tomorrow" state this writes.

use fmlev_mem::LinuxMemoryDriver;
use serde::Serialize;

use crate::error::{CoreError, Result};
use crate::native_rtti::{read_len_string, ModuleImage};
use crate::native_transfer::{apply_transaction, NativeEdit};
use crate::search_index::{is_leap, GameDay};

/// Current game date (packed `year << 16 | flags | day`) the unhappiness routine stamps on events.
const TODAY_RVA: usize = 0x4df_3c18;
const PLAYER_TYPE: &str = ".?AVACTUAL_PLAYER@db@@";
const INJURY_TYPE: &str = ".?AVINJURY@db@@";
const CONTRACT_TYPES: [&str; 3] = [".?AVFULL_CONTRACT@db@@", ".?AVLOAN_CONTRACT@db@@", ".?AVB_CLUB_CONTRACT@db@@"];

const PERSON: usize = 0x288;
const INJURIES: usize = 0xf8;
const SHARPNESS: usize = 0x258;
const JADEDNESS: usize = 0x25a;
const CONDITION: usize = 0x25c;
const FULL: i16 = 10_000;
const RESTED: i16 = -500;
const OWN_CONTRACT: usize = 0x330;
/// Pointer to four more contract slots (loan and B-club contracts).
const OTHER_CONTRACTS: usize = 0x338;

const INJURY_KIND: usize = 0x8;
const INJURY_START: usize = 0x20;
const INJURY_DAYS: usize = 0x28;
const KIND_NAME: usize = 0x18;
const MAX_INJURIES: usize = 8;

const EVENTS: usize = 0x30;
const EVENT_SLOTS: usize = 10;
const EVENT_HEAD: usize = 0x58;
const EVENT_END: usize = 0x4;
const EVENT_STAGE: usize = 0x18;

fn invalid(message: &str) -> CoreError {
    CoreError::InvalidValue(message.to_owned())
}

fn good_ptr(p: usize) -> bool {
    p > 0x10000 && p % 4 == 0 && p < 0x8000_0000_0000
}

fn unpack(raw: u32) -> Option<GameDay> {
    GameDay::new((raw >> 16) as u16, (raw & 0x1ff) as u16)
}

/// The game's "no date" value (1 January 1900), whatever its flag bits are.
fn is_no_date(raw: u32) -> bool {
    raw >> 16 == 0x76c && raw & 0x1ff == 1
}

fn day_number(date: GameDay) -> i64 {
    (1900..date.year).map(|y| if is_leap(y) { 366 } else { 365 }).sum::<i64>() + i64::from(date.day)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Injury {
    #[serde(skip)]
    address: usize,
    pub name: Option<String>,
    pub start: GameDay,
    pub days_since_start: u16,
    /// Days until full recovery and until light training, both counted from `start`.
    pub total_days: u16,
    pub light_training_days: u16,
    pub days_left: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Welfare {
    pub injuries: Vec<Injury>,
    /// 0..=10000.
    pub condition: i16,
    /// 0..=10000.
    pub match_sharpness: i16,
    /// Lower is fresher; the game's own heal sets -500.
    pub jadedness: i16,
    /// Happiness events without an end date.
    pub open_concerns: usize,
    #[serde(skip)]
    events: Vec<(usize, u32)>,
    #[serde(skip)]
    today: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WelfareAction {
    Heal,
    ClearUnhappiness,
}

/// Today's packed game date.
pub fn read_today(driver: &LinuxMemoryDriver, image: &ModuleImage) -> Result<u32> {
    let raw = driver.read::<u32>(image.base + TODAY_RVA)?;
    match unpack(raw) {
        Some(date) if date.year >= 2020 => Ok(raw),
        _ => Err(invalid("The current game date could not be read; load a save first")),
    }
}

fn read_injuries(driver: &LinuxMemoryDriver, image: &ModuleImage, actual: usize, today: GameDay) -> Result<Vec<Injury>> {
    let block = driver.read_ptr(actual + INJURIES)?;
    if block == 0 {
        return Ok(Vec::new());
    }
    if !good_ptr(block) {
        return Err(invalid("Injury list pointer is not valid"));
    }
    let [begin, end, capacity] = driver.read::<[usize; 3]>(block)?;
    if begin == end {
        return Ok(Vec::new());
    }
    if !good_ptr(begin) || end < begin || capacity < end || (end - begin) % 8 != 0 || (end - begin) / 8 > MAX_INJURIES {
        return Err(invalid("Injury list failed validation"));
    }
    (begin..end).step_by(8).map(|slot| {
        let address = driver.read_ptr(slot)?;
        let kind = if good_ptr(address) { driver.read_ptr(address + INJURY_KIND)? } else { 0 };
        if !good_ptr(kind) || !image.is_type(driver, kind, INJURY_TYPE) {
            return Err(invalid("Injury record failed validation"));
        }
        let start = unpack(driver.read::<u32>(address + INJURY_START)?).ok_or_else(|| invalid("Injury start date is not valid"))?;
        let [total, light] = driver.read::<[u16; 2]>(address + INJURY_DAYS)?;
        let elapsed = u16::try_from(day_number(today) - day_number(start)).map_err(|_| invalid("Injury starts in the future"))?;
        if light > total || elapsed >= total {
            return Err(invalid("Injury length failed validation (FM26 may be processing the day; try again)"));
        }
        Ok(Injury {
            address,
            name: read_len_string(driver, driver.read_ptr(kind + KIND_NAME)?, 128),
            start,
            days_since_start: elapsed,
            total_days: total,
            light_training_days: light,
            days_left: total - elapsed,
        })
    }).collect()
}

/// `(event address, raw end date)` of every happiness event without an end date.
fn open_events(driver: &LinuxMemoryDriver, image: &ModuleImage, actual: usize) -> Result<Vec<(usize, u32)>> {
    let mut contracts = vec![driver.read_ptr(actual + OWN_CONTRACT)?];
    let holder = driver.read_ptr(actual + OTHER_CONTRACTS)?;
    if holder != 0 {
        if !good_ptr(holder) {
            return Err(invalid("Contract holder pointer is not valid"));
        }
        contracts.extend(driver.read::<[usize; 4]>(holder)?);
    }
    let mut open = Vec::new();
    for contract in contracts.into_iter().filter(|&c| c != 0) {
        if !good_ptr(contract)
            || !image.type_of(driver, contract).is_some_and(|t| CONTRACT_TYPES.contains(&t.as_str()))
            || driver.read_ptr(contract + 8)? != actual + PERSON
        {
            return Err(invalid("Player contract type or owner could not be verified"));
        }
        let ring = driver.read_ptr(contract + EVENTS)?;
        if ring == 0 {
            continue;
        }
        if !good_ptr(ring) {
            return Err(invalid("Happiness event list pointer is not valid"));
        }
        let (count, head) = (usize::from(driver.read::<u8>(ring)?), usize::from(driver.read::<u8>(ring + EVENT_HEAD)?));
        if count > EVENT_SLOTS || head >= EVENT_SLOTS {
            return Err(invalid("Happiness event list failed validation"));
        }
        for i in 0..count {
            let event = driver.read_ptr(ring + 8 + (head + i) % EVENT_SLOTS * 8)?;
            if !good_ptr(event) {
                return Err(invalid("Happiness event failed validation"));
            }
            let end = driver.read::<u32>(event + EVENT_END)?;
            if is_no_date(end) {
                if !(-5..=5).contains(&driver.read::<i8>(event + EVENT_STAGE)?) {
                    return Err(invalid("Happiness event stage is out of range"));
                }
                open.push((event, end));
            } else if unpack(end).is_none() {
                return Err(invalid("Happiness event date is not valid"));
            }
        }
    }
    Ok(open)
}

/// Reads injuries, fitness and open concerns of the ACTUAL_PLAYER at `actual`; any failed guard is an error.
pub fn read_welfare(driver: &LinuxMemoryDriver, image: &ModuleImage, actual: usize, today: u32) -> Result<Welfare> {
    if !good_ptr(actual) || !image.is_type(driver, actual, PLAYER_TYPE) {
        return Err(invalid("Injuries and happiness are unavailable for this native player type"));
    }
    let date = unpack(today).ok_or_else(|| invalid("The current game date is not valid"))?;
    let (condition, match_sharpness, jadedness) = (
        driver.read::<i16>(actual + CONDITION)?,
        driver.read::<i16>(actual + SHARPNESS)?,
        driver.read::<i16>(actual + JADEDNESS)?,
    );
    if ![condition, match_sharpness].iter().all(|v| (0..=FULL).contains(v)) || !(-1_000..=FULL).contains(&jadedness) {
        return Err(invalid("Player fitness values are out of range"));
    }
    let events = open_events(driver, image, actual)?;
    Ok(Welfare {
        injuries: read_injuries(driver, image, actual, date)?,
        condition,
        match_sharpness,
        jadedness,
        open_concerns: events.len(),
        events,
        today,
    })
}

fn scalar<const N: usize>(address: usize, old: [u8; N], next: [u8; N], label: &'static str) -> NativeEdit {
    NativeEdit::new(address, old.to_vec(), next.to_vec(), label)
}

/// Applies `action` in one transaction. Returns false when nothing needed changing.
pub fn apply_welfare(driver: &LinuxMemoryDriver, image: &ModuleImage, actual: usize, today: u32, action: WelfareAction) -> Result<bool> {
    let now = read_welfare(driver, image, actual, today)?;
    let mut edits = Vec::new();
    match action {
        WelfareAction::Heal => {
            for injury in &now.injuries {
                let total = injury.days_since_start + 1;
                let light = injury.light_training_days.min(injury.days_since_start);
                let pair = |t: u16, l: u16| (u32::from(l) << 16 | u32::from(t)).to_le_bytes();
                edits.push(scalar(injury.address + INJURY_DAYS, pair(injury.total_days, injury.light_training_days), pair(total, light), "injury length"));
            }
            for (offset, old, next, label) in [
                (CONDITION, now.condition, FULL, "condition"),
                (SHARPNESS, now.match_sharpness, FULL, "match sharpness"),
                (JADEDNESS, now.jadedness, RESTED, "jadedness"),
            ] {
                edits.push(scalar(actual + offset, old.to_le_bytes(), next.to_le_bytes(), label));
            }
        }
        WelfareAction::ClearUnhappiness => {
            for &(event, end) in &now.events {
                edits.push(scalar(event + EVENT_END, end.to_le_bytes(), now.today.to_le_bytes(), "happiness event end date"));
            }
        }
    }
    edits.retain(|e| e.old != e.next);
    if edits.is_empty() {
        return Ok(false);
    }
    apply_transaction(driver, &edits)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_rtti::fake::FakeImage;

    const TODAY: u32 = 2029 << 16 | 0x3a00 | 175;
    const NO_DATE: u32 = 0x076c_0001;

    fn driver() -> LinuxMemoryDriver {
        LinuxMemoryDriver::new(std::process::id() as i32)
    }
    fn addr(v: &mut [u64]) -> usize {
        v.as_mut_ptr() as usize
    }
    fn put<T: Copy>(address: usize, value: T) {
        driver().write(address, &value).unwrap();
    }

    struct Fake {
        image: FakeImage,
        player: Vec<u64>,
        contract: Vec<u64>,
        injury: Vec<u64>,
        ring: Vec<u64>,
        events: Vec<u64>,
        _keep: Vec<Vec<u64>>,
    }

    fn fake() -> Fake {
        let mut image = FakeImage::new();
        let (pv, cv, iv) = (image.add_type(PLAYER_TYPE), image.add_type(CONTRACT_TYPES[0]), image.add_type(INJURY_TYPE));
        let (mut player, mut contract, mut injury) = (vec![0u64; 0x80], vec![0u64; 0x20], vec![0u64; 8]);
        let (mut kind, mut block, mut slot) = (vec![0u64; 8], vec![0u64; 3], vec![0u64; 1]);
        let (mut ring, mut events) = (vec![0u64; 12], vec![0u64; 8]);
        let actual = addr(&mut player);
        put(actual, pv as u64);
        put(actual + CONDITION, 6200i16);
        put(actual + SHARPNESS, 4000i16);
        put(actual + JADEDNESS, 120i16);
        put(actual + INJURIES, addr(&mut block) as u64);
        slot[0] = addr(&mut injury) as u64;
        block[0] = addr(&mut slot) as u64;
        block[1] = block[0] + 8;
        block[2] = block[1];
        put(addr(&mut kind), iv as u64);
        put(addr(&mut injury) + INJURY_KIND, addr(&mut kind) as u64);
        put(addr(&mut injury) + INJURY_START, 2029u32 << 16 | 0x4200 | 165);
        put(addr(&mut injury) + INJURY_DAYS, [90u16, 60]);
        put(actual + OWN_CONTRACT, addr(&mut contract) as u64);
        put(addr(&mut contract), cv as u64);
        put(addr(&mut contract) + 8, (actual + PERSON) as u64);
        put(addr(&mut contract) + EVENTS, addr(&mut ring) as u64);
        // Two events in a wrapped ring (slots 9 and 0): one open, one already closed.
        put(addr(&mut ring), 2u8);
        put(addr(&mut ring) + EVENT_HEAD, 9u8);
        ring[1 + 9] = addr(&mut events) as u64;
        ring[1] = addr(&mut events) as u64 + 32;
        put(addr(&mut events) + EVENT_END, NO_DATE);
        put(addr(&mut events) + EVENT_STAGE, 2i8);
        put(addr(&mut events) + 32 + EVENT_END, 2028u32 << 16 | 10);
        Fake { image, player, contract, injury, ring, events, _keep: vec![kind, block, slot] }
    }

    #[test]
    fn heal_makes_the_injury_end_tomorrow_and_restores_fitness_without_touching_the_list() {
        let mut f = fake();
        let (d, image, actual) = (driver(), f.image.image(), addr(&mut f.player));
        let before = read_welfare(&d, &image, actual, TODAY).unwrap();
        assert_eq!((before.injuries[0].days_since_start, before.injuries[0].days_left, before.open_concerns), (10, 80, 1));
        let list = f._keep[1].clone();
        assert!(apply_welfare(&d, &image, actual, TODAY, WelfareAction::Heal).unwrap());
        let after = read_welfare(&d, &image, actual, TODAY).unwrap();
        let injury = &after.injuries[0];
        assert_eq!((injury.total_days, injury.light_training_days, injury.days_left), (11, 10, 1));
        assert_eq!((after.condition, after.match_sharpness, after.jadedness), (10_000, 10_000, -500));
        assert_eq!(after.open_concerns, 1);
        assert_eq!(f._keep[1], list);
        assert!(!apply_welfare(&d, &image, actual, TODAY, WelfareAction::Heal).unwrap());
    }

    #[test]
    fn unhappiness_closes_only_open_events_with_todays_date() {
        let mut f = fake();
        let (d, image, actual) = (driver(), f.image.image(), addr(&mut f.player));
        assert!(apply_welfare(&d, &image, actual, TODAY, WelfareAction::ClearUnhappiness).unwrap());
        assert_eq!(d.read::<u32>(addr(&mut f.events) + EVENT_END).unwrap(), TODAY);
        assert_eq!(d.read::<u32>(addr(&mut f.events) + 32 + EVENT_END).unwrap(), 2028 << 16 | 10);
        let after = read_welfare(&d, &image, actual, TODAY).unwrap();
        assert_eq!((after.open_concerns, after.condition, after.injuries[0].total_days), (0, 6200, 90));
        assert!(!apply_welfare(&d, &image, actual, TODAY, WelfareAction::ClearUnhappiness).unwrap());
    }

    #[test]
    fn broken_records_are_refused_before_any_write() {
        let mut f = fake();
        let (d, image, actual) = (driver(), f.image.image(), addr(&mut f.player));
        // Another person's contract.
        put(addr(&mut f.contract) + 8, 0x1234_5678u64);
        assert!(apply_welfare(&d, &image, actual, TODAY, WelfareAction::Heal).is_err());
        put(addr(&mut f.contract) + 8, (actual + PERSON) as u64);
        // More events than slots, then an injury that should already be over.
        put(addr(&mut f.ring), 11u8);
        assert!(read_welfare(&d, &image, actual, TODAY).is_err());
        put(addr(&mut f.ring), 2u8);
        put(addr(&mut f.injury) + INJURY_DAYS, [10u16, 5]);
        assert!(apply_welfare(&d, &image, actual, TODAY, WelfareAction::Heal).is_err());
        assert_eq!(d.read::<i16>(actual + CONDITION).unwrap(), 6200);
    }

    #[test]
    fn day_numbers_cross_years_and_leap_days() {
        let n = |y, d| day_number(GameDay::new(y, d).unwrap());
        assert_eq!(n(2029, 1) - n(2028, 366), 1);
        assert_eq!(n(2030, 175) - n(2029, 175), 365);
    }
}
