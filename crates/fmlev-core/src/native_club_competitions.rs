//! Competitions a club takes part in, for "register anytime" on all of them at once.
//!
//! Read live on FM26 build 0x6a229e8a (PID 6091, 2026-11-20, read-only):
//! - Club teams: vector at club + 0x18/+0x20; every element is a `TEAM` whose +0x30 is the club.
//! - A `TEAM` holds several `COMP` pointers in its first 0x1c0 bytes. +0x50 is the current league
//!   (Persib: Indonesian Super League, Huddersfield: League One, Mallorca: Spanish First Division);
//!   +0x60/+0x108/+0x118 look like neighbouring or previous-season leagues. +0x98 is the current
//!   continental competition (2026-12-06, PID 4253: Man City, Bayern and Arsenal UEFA Champions
//!   League; Persib and Kawasaki Frontale Asian Champions League Elite, matching their ACL fixture on
//!   screen; clubs outside continental play have none). +0x150 is something else (Man City: UEFA
//!   Conference League). +0x50 and +0x98 count as proof of membership; the other links are reported
//!   as "linked, not confirmed".
//! - League membership: COMP + 0xb0 -> `ACTUAL_COMP`, stage vector at +0x1c0/+0x1c8; a
//!   `LEAGUE_STAGE` lists standings rows at +0xc0/+0xc8 and each row's team pointer is at +0x88.
//!   A club team found in a row is a confirmed member.
//! - Cup and group stages keep their entrants elsewhere (not mapped): domestic cups the club is in
//!   are not found here. Their stage gate read open (1) on every save checked so far, and the
//!   manager registration bit already covers continental competitions.

use fmlev_mem::LinuxMemoryDriver;
use serde::Serialize;

use crate::error::{CoreError, Result};
use crate::native_rtti::{read_len_string, ModuleImage};

const COMP_TYPE: &str = ".?AVCOMP@db@@";
const TEAM_TYPE: &str = ".?AVTEAM@db@@";
const ACTUAL_COMP_TYPE: &str = ".?AVACTUAL_COMP@sicomps@@";
const LEAGUE_STAGE_TYPE: &str = ".?AVLEAGUE_STAGE@sicomps@@";

const CLUB_TEAMS: usize = 0x18;
const TEAM_CLUB: usize = 0x30;
const TEAM_SCAN_BYTES: usize = 0x1c0;
/// Team + 0x50: the team's current league (matched on three clubs).
pub const CURRENT_LEAGUE_OFFSET: usize = 0x50;
/// Team + 0x98: the team's current continental competition (matched on five clubs and one fixture).
pub const CONTINENTAL_OFFSET: usize = 0x98;
const COMP_ACT: usize = 0xb0;
const ACT_STAGES: usize = 0x1c0;
const STAGE_ROWS: usize = 0xc0;
const ROW_TEAM: usize = 0x88;
const MAX_TEAMS: usize = 16;
const MAX_STAGES: usize = 32;
const MAX_ROWS: usize = 64;

fn invalid(message: &str) -> CoreError {
    CoreError::InvalidValue(message.to_owned())
}

fn good_ptr(p: usize) -> bool {
    p > 0x10000 && p % 8 == 0 && p < 0x8000_0000_0000
}

/// One competition linked to the club.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ClubCompetition {
    #[serde(skip)]
    pub address: usize,
    pub comp_index: i32,
    pub comp_uid: i32,
    pub name: Option<String>,
    /// Team-object offsets (`team+0x..`) that point at this competition.
    pub team_links: Vec<String>,
    /// A club team is a row of one of its league tables.
    pub in_league_table: bool,
    /// The game built a registration screen session for a club team and this competition.
    pub registration_session: bool,
    /// Membership is proven (league table row or the team's current-league pointer).
    pub confirmed: bool,
}

fn read_vector(driver: &LinuxMemoryDriver, at: usize, max: usize) -> Result<Vec<usize>> {
    let (begin, end) = (driver.read_ptr(at)?, driver.read_ptr(at + 8)?);
    if begin == 0 && end == 0 {
        return Ok(Vec::new());
    }
    if !good_ptr(begin) || end < begin || (end - begin) % 8 != 0 || (end - begin) / 8 > max {
        return Err(invalid("Vector failed validation"));
    }
    (0..(end - begin) / 8).map(|i| Ok(driver.read_ptr(begin + i * 8)?)).collect()
}

/// The club's validated teams (TEAM type, owner back-pointer equals the club).
fn club_teams(driver: &LinuxMemoryDriver, image: &ModuleImage, club: usize) -> Result<Vec<usize>> {
    let teams: Vec<usize> = read_vector(driver, club + CLUB_TEAMS, MAX_TEAMS)?
        .into_iter()
        .filter(|&team| good_ptr(team) && image.is_type(driver, team, TEAM_TYPE) && driver.read_ptr(team + TEAM_CLUB).ok() == Some(club))
        .collect();
    if teams.is_empty() {
        return Err(invalid("Club has no validated team"));
    }
    Ok(teams)
}

/// True when one of `teams` is a standings row of a league stage of `comp`.
fn in_league_table(driver: &LinuxMemoryDriver, image: &ModuleImage, comp: usize, teams: &[usize]) -> bool {
    let Ok(act) = driver.read_ptr(comp + COMP_ACT) else { return false };
    if !good_ptr(act) || !image.is_type(driver, act, ACTUAL_COMP_TYPE) {
        return false;
    }
    let Ok(stages) = read_vector(driver, act + ACT_STAGES, MAX_STAGES) else { return false };
    stages.into_iter().filter(|&s| good_ptr(s) && image.is_type(driver, s, LEAGUE_STAGE_TYPE)).any(|stage| {
        read_vector(driver, stage + STAGE_ROWS, MAX_ROWS).is_ok_and(|rows| {
            rows.into_iter().any(|row| good_ptr(row) && driver.read_ptr(row + ROW_TEAM).is_ok_and(|t| teams.contains(&t)))
        })
    })
}

fn comp_name(driver: &LinuxMemoryDriver, comp: usize) -> Option<String> {
    [0x40, 0x48, 0x50].into_iter().find_map(|o| read_len_string(driver, driver.read_ptr(comp + o).ok()?, 256))
}

/// Competitions linked to the club record at `club` (address already validated by the caller).
pub fn club_competitions_with(driver: &LinuxMemoryDriver, image: &ModuleImage, club: usize) -> Result<Vec<ClubCompetition>> {
    let teams = club_teams(driver, image, club)?;
    let mut found: Vec<ClubCompetition> = Vec::new();
    for &team in &teams {
        for offset in (0..TEAM_SCAN_BYTES).step_by(8) {
            let Ok(comp) = driver.read_ptr(team + offset) else { continue };
            if !good_ptr(comp) || !image.is_type(driver, comp, COMP_TYPE) {
                continue;
            }
            let ids = driver.read::<[i32; 3]>(comp + 8)?;
            if ids[1] != ids[2] {
                continue;
            }
            let link = format!("team+{offset:#x}");
            let entry = match found.iter_mut().find(|c| c.address == comp) {
                Some(entry) => entry,
                None => {
                    found.push(ClubCompetition {
                        address: comp,
                        comp_index: ids[0],
                        comp_uid: ids[1],
                        name: comp_name(driver, comp),
                        team_links: Vec::new(),
                        in_league_table: false,
                        registration_session: false,
                        confirmed: false,
                    });
                    found.last_mut().unwrap()
                }
            };
            if !entry.team_links.contains(&link) {
                entry.team_links.push(link);
            }
            if offset == CURRENT_LEAGUE_OFFSET || offset == CONTINENTAL_OFFSET {
                entry.confirmed = true;
            }
        }
    }
    for entry in &mut found {
        entry.in_league_table = in_league_table(driver, image, entry.address, &teams);
        entry.confirmed |= entry.in_league_table;
    }
    found.sort_by_key(|c| (!c.confirmed, c.comp_index));
    Ok(found)
}

/// Marks (or adds) the competitions of registration sessions `(team, comp)` whose team belongs to the club.
/// A session is the game's own list of what the team registers for, so it proves membership.
pub fn merge_session_competitions_with(
    driver: &LinuxMemoryDriver,
    image: &ModuleImage,
    club: usize,
    sessions: &[(usize, usize)],
    found: &mut Vec<ClubCompetition>,
) -> Result<()> {
    let teams = club_teams(driver, image, club)?;
    for &(team, comp) in sessions {
        if !teams.contains(&team) || !good_ptr(comp) || !image.is_type(driver, comp, COMP_TYPE) {
            continue;
        }
        if let Some(entry) = found.iter_mut().find(|c| c.address == comp) {
            entry.registration_session = true;
            entry.confirmed = true;
            continue;
        }
        let ids = driver.read::<[i32; 3]>(comp + 8)?;
        if ids[1] != ids[2] {
            continue;
        }
        found.push(ClubCompetition {
            address: comp,
            comp_index: ids[0],
            comp_uid: ids[1],
            name: comp_name(driver, comp),
            team_links: Vec::new(),
            in_league_table: in_league_table(driver, image, comp, &teams),
            registration_session: true,
            confirmed: true,
        });
    }
    found.sort_by_key(|c| (!c.confirmed, c.comp_index));
    Ok(())
}

/// [`merge_session_competitions_with`] on the live game.
pub fn merge_session_competitions(driver: &LinuxMemoryDriver, club: usize, sessions: &[(usize, usize)], found: &mut Vec<ClubCompetition>) -> Result<()> {
    let image = ModuleImage::discover(driver)?.ok_or_else(|| invalid("game_plugin.dll is not mapped; attach to FM26 first"))?;
    merge_session_competitions_with(driver, &image, club, sessions, found)
}

/// Same as [`club_competitions_with`] on the live game; fails closed without the known build.
pub fn club_competitions(driver: &LinuxMemoryDriver, club: usize) -> Result<Vec<ClubCompetition>> {
    let image = ModuleImage::discover(driver)?.ok_or_else(|| invalid("game_plugin.dll is not mapped; attach to FM26 first"))?;
    club_competitions_with(driver, &image, club)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_rtti::fake::FakeImage;

    fn driver() -> LinuxMemoryDriver {
        LinuxMemoryDriver::new(std::process::id() as i32)
    }
    fn words(n: usize) -> Vec<u64> {
        vec![0u64; n]
    }
    fn addr(v: &mut [u64]) -> usize {
        v.as_mut_ptr() as usize
    }
    fn put<T: Copy>(address: usize, value: T) {
        driver().write(address, &value).unwrap();
    }
    fn set_vec(at: usize, items: &mut [u64]) {
        let b = addr(items);
        put(at, b as u64);
        put(at + 8, (b + items.len() * 8) as u64);
        put(at + 16, (b + items.len() * 8) as u64);
    }

    #[test]
    fn finds_current_league_table_membership_and_unconfirmed_links() {
        let mut image = FakeImage::new();
        let comp_vt = image.add_type(COMP_TYPE);
        let team_vt = image.add_type(TEAM_TYPE);
        let act_vt = image.add_type(ACTUAL_COMP_TYPE);
        let stage_vt = image.add_type(LEAGUE_STAGE_TYPE);
        let (mut club, mut team, mut stranger) = (words(0x40), words(0x40), words(0x40));
        let (mut league, mut cup, mut other) = (words(0x40), words(0x40), words(0x40));
        let (mut act, mut stage, mut row) = (words(0x40), words(0x40), words(0x20));
        let mut teams = vec![addr(&mut team) as u64, addr(&mut stranger) as u64];
        let mut stages = vec![addr(&mut stage) as u64];
        let mut rows = vec![addr(&mut row) as u64];
        set_vec(addr(&mut club) + CLUB_TEAMS, &mut teams);
        put(addr(&mut team), team_vt as u64);
        put(addr(&mut team) + TEAM_CLUB, addr(&mut club) as u64);
        // A team of another club is ignored even when it links a competition.
        put(addr(&mut stranger), team_vt as u64);
        put(addr(&mut stranger) + 0x50, addr(&mut other) as u64);
        for (comp, (index, uid)) in [(&mut league, (5, 50)), (&mut cup, (6, 60)), (&mut other, (7, 70))] {
            put(addr(comp), comp_vt as u64);
            put(addr(comp) + 8, [index, uid, uid]);
        }
        put(addr(&mut team) + 0x60, addr(&mut league) as u64);
        put(addr(&mut team) + 0x150, addr(&mut cup) as u64);
        // League membership through its standings table only (no current-league pointer).
        put(addr(&mut league) + COMP_ACT, addr(&mut act) as u64);
        put(addr(&mut act), act_vt as u64);
        set_vec(addr(&mut act) + ACT_STAGES, &mut stages);
        put(addr(&mut stage), stage_vt as u64);
        set_vec(addr(&mut stage) + STAGE_ROWS, &mut rows);
        put(addr(&mut row) + ROW_TEAM, addr(&mut team) as u64);

        let found = club_competitions_with(&driver(), &image.image(), addr(&mut club)).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].comp_index, found[0].in_league_table, found[0].confirmed), (5, true, true));
        assert_eq!(found[0].team_links, vec!["team+0x60".to_owned()]);
        assert_eq!((found[1].comp_index, found[1].in_league_table, found[1].confirmed), (6, false, false));

        // The current-league pointer alone confirms membership.
        put(addr(&mut team) + 0x150, 0u64);
        put(addr(&mut team) + 0x50, addr(&mut cup) as u64);
        let found = club_competitions_with(&driver(), &image.image(), addr(&mut club)).unwrap();
        assert!(found.iter().all(|c| c.confirmed));
        drop((league, cup, other, act, stage, row, stranger));
    }

    #[test]
    fn registration_sessions_confirm_and_add_competitions_of_club_teams_only() {
        let mut image = FakeImage::new();
        let comp_vt = image.add_type(COMP_TYPE);
        let team_vt = image.add_type(TEAM_TYPE);
        let (mut club, mut team, mut stranger) = (words(0x40), words(0x40), words(0x40));
        let (mut linked, mut cup) = (words(0x40), words(0x40));
        let mut teams = vec![addr(&mut team) as u64];
        set_vec(addr(&mut club) + CLUB_TEAMS, &mut teams);
        put(addr(&mut team), team_vt as u64);
        put(addr(&mut team) + TEAM_CLUB, addr(&mut club) as u64);
        put(addr(&mut stranger), team_vt as u64);
        for (comp, (index, uid)) in [(&mut linked, (3, 30)), (&mut cup, (4, 40))] {
            put(addr(comp), comp_vt as u64);
            put(addr(comp) + 8, [index, uid, uid]);
        }
        put(addr(&mut team) + 0x150, addr(&mut linked) as u64);
        let image = image.image();
        let mut found = club_competitions_with(&driver(), &image, addr(&mut club)).unwrap();
        assert!(!found[0].confirmed);
        // The continental link (team + 0x98) is proof on its own.
        put(addr(&mut team) + CONTINENTAL_OFFSET, addr(&mut linked) as u64);
        assert!(club_competitions_with(&driver(), &image, addr(&mut club)).unwrap()[0].confirmed);
        put(addr(&mut team) + CONTINENTAL_OFFSET, 0u64);
        let sessions = [(addr(&mut team), addr(&mut linked)), (addr(&mut team), addr(&mut cup)), (addr(&mut stranger), addr(&mut cup) + 8)];
        merge_session_competitions_with(&driver(), &image, addr(&mut club), &sessions, &mut found).unwrap();
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|c| c.confirmed && c.registration_session));
        assert_eq!(found[1].comp_index, 4);
        assert!(found[1].team_links.is_empty());
        drop(stranger);
    }

    #[test]
    fn a_club_without_its_own_team_is_refused() {
        let mut image = FakeImage::new();
        let team_vt = image.add_type(TEAM_TYPE);
        let (mut club, mut team) = (words(0x10), words(0x10));
        let mut teams = vec![addr(&mut team) as u64];
        set_vec(addr(&mut club) + CLUB_TEAMS, &mut teams);
        put(addr(&mut team), team_vt as u64);
        assert!(club_competitions_with(&driver(), &image.image(), addr(&mut club)).is_err());
    }
}
