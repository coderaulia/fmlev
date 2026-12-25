//! Club-wide tools over the club's native team and squad vectors.
use std::collections::HashSet;

use fmlev_mem::LinuxMemoryDriver;

use super::GameContextManager;
use crate::error::{CoreError, Result};
use crate::native_club::NativeClubRecord;
use crate::native_player::{read_player_uid, NativePlayerRecord, SquadMoraleReport, MORALE_MAX};
use crate::native_rtti::ModuleImage;
use crate::native_transfer::{SquadVector, ACTUAL_PLAYER_OFFSET, CONTRACT_OFFSET, PERSON_OFFSET};

fn invalid(message: &str) -> CoreError {
    CoreError::InvalidValue(message.into())
}

fn club_teams(
    driver: &LinuxMemoryDriver,
    image: &ModuleImage,
    club: &NativeClubRecord,
) -> Result<HashSet<usize>> {
    club.validate(driver)?;
    if !image.is_type(driver, club.club, ".?AVCLUB@db@@") {
        return Err(invalid("Selected club type could not be verified"));
    }
    let [begin, end, capacity] = driver.read::<[usize; 3]>(club.club + 0x18)?;
    if begin <= 0x10000
        || begin >= end
        || end > capacity
        || capacity - begin > 0x10000
        || [begin, end, capacity].iter().any(|ptr| ptr % 8 != 0)
    {
        return Err(invalid("Club team vector is invalid or empty"));
    }
    let mut teams = HashSet::new();
    for slot in (begin..end).step_by(8) {
        let team = driver.read_ptr(slot)?;
        if !image.is_type(driver, team, ".?AVTEAM@db@@")
            || driver.read::<i32>(team + 8)? <= 0
            || driver.read::<u32>(team + 0xc)? == 0
            || driver.read_ptr(team + 0x30)? != club.club
            || !teams.insert(team)
        {
            return Err(invalid(
                "Club team identity or ownership could not be verified",
            ));
        }
    }
    Ok(teams)
}

fn club_player(
    driver: &LinuxMemoryDriver,
    image: &ModuleImage,
    actual: usize,
    teams: &HashSet<usize>,
) -> Result<NativePlayerRecord> {
    if !image.is_type(driver, actual, ".?AVACTUAL_PLAYER@db@@") {
        return Err(invalid("Invalid squad player type"));
    }
    let address = actual + ACTUAL_PLAYER_OFFSET;
    let person = address + PERSON_OFFSET;
    let contract = driver.read_ptr(address + CONTRACT_OFFSET)?;
    if !image.is_type(driver, address, ".?AVPLAYING_DATA@db@@")
        || !image.is_type(driver, person, ".?AVACTUAL_PLAYER@db@@")
        || !image.is_type(driver, contract, ".?AVFULL_CONTRACT@db@@")
        || driver.read_ptr(contract + 8)? != person
        || !teams.contains(&driver.read_ptr(contract + 0x10)?)
    {
        return Err(invalid(
            "Squad player or contract ownership could not be verified",
        ));
    }
    let index = driver.read::<i32>(person + 8)?;
    if index <= 0 {
        return Err(invalid("Invalid squad player index"));
    }
    Ok(NativePlayerRecord {
        address,
        pid: driver.pid(),
        index,
        uid: read_player_uid(driver, address)?,
        player_vtable: driver.read_ptr(address)?,
        person_vtable: driver.read_ptr(person)?,
        attributes_verified: false,
    })
}

impl GameContextManager {
    pub fn apply_all_club_squads(
        &self,
        club_id: i32,
        tool: &str,
        years: i32,
    ) -> Result<SquadMoraleReport> {
        let operation: fn(&NativePlayerRecord, &LinuxMemoryDriver, i32) -> Result<bool> = match tool
        {
            "inspire" => |player, driver, _| Ok(player.write_morale(driver, MORALE_MAX)?.is_some()),
            "destroy" => |player, driver, _| Ok(player.write_morale(driver, 1)?.is_some()),
            "renew" if (1..=10).contains(&years) => |player, driver, years| {
                player.extend_contract(driver, years)?;
                Ok(true)
            },
            _ => return Err(invalid("Invalid club squad tool or renewal term")),
        };
        let driver = self
            .session
            .as_ref()
            .filter(|s| s.bases.game_assembly_base.is_some())
            .map(|s| s.driver)
            .ok_or_else(|| invalid("Attach to FM26 first"))?;
        let image = ModuleImage::discover(&driver)?
            .ok_or_else(|| invalid("game_plugin.dll is not mapped"))?;
        let club = NativeClubRecord::discover(&driver, club_id)?;
        let teams = club_teams(&driver, &image, &club)?;

        // Resolve all squad vectors before applying the first edit and visit shared entries only once.
        let mut members = HashSet::new();
        for team in &teams {
            members.extend(SquadVector::read(&driver, *team)?.entries(&driver)?);
        }
        let mut report = SquadMoraleReport::default();
        for actual in members {
            let outcome = club_player(&driver, &image, actual, &teams)
                .and_then(|player| operation(&player, &driver, years));
            match outcome {
                Ok(true) => report.changed += 1,
                Ok(false) => report.unchanged += 1,
                Err(_) => report.skipped += 1,
            }
        }
        if report.changed + report.unchanged == 0 {
            return Err(invalid(
                "No eligible player could be edited in the club's squads",
            ));
        }
        Ok(report)
    }
}
