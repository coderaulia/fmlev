//! Live injuries, fitness and unhappiness (see native_welfare.rs).
use fmlev_mem::LinuxMemoryDriver;

use super::GameContextManager;
use crate::error::{CoreError, Result};
use crate::native_player::{NativePlayerRecord, SquadMoraleReport};
use crate::native_rtti::ModuleImage;
use crate::native_transfer::ACTUAL_PLAYER_OFFSET;
use crate::native_welfare::{apply_welfare, read_today, read_welfare, Welfare, WelfareAction};

fn actual(record: &NativePlayerRecord) -> usize {
    record.address() - ACTUAL_PLAYER_OFFSET
}

fn image(driver: &LinuxMemoryDriver) -> Result<ModuleImage> {
    ModuleImage::discover(driver)?.ok_or_else(|| CoreError::InvalidValue("game_plugin.dll is not mapped".into()))
}

/// Applies `action` to every player sharing `anchor`'s contract team, one transaction per player.
/// Players that fail a guard are skipped and counted.
pub fn apply_squad_welfare(driver: &LinuxMemoryDriver, anchor: &NativePlayerRecord, action: WelfareAction) -> Result<SquadMoraleReport> {
    let image = image(driver)?;
    let today = read_today(driver, &image)?;
    let mut report = SquadMoraleReport::default();
    for player in anchor.teammates(driver)? {
        match apply_welfare(driver, &image, actual(&player), today, action) {
            Ok(true) => report.changed += 1,
            Ok(false) => report.unchanged += 1,
            Err(_) => report.skipped += 1,
        }
    }
    if report.changed + report.unchanged == 0 {
        return Err(CoreError::InvalidValue("No player of this squad could be validated".into()));
    }
    Ok(report)
}

impl GameContextManager {
    /// Reads a player's welfare, after applying `edit` (`uid` must still match) when given.
    pub fn player_welfare(&mut self, id: i32, edit: Option<(u32, WelfareAction)>) -> Result<(u32, bool, Welfare)> {
        let driver = self.session.as_ref().filter(|s| s.bases.game_assembly_base.is_some())
            .map(|s| s.driver).ok_or_else(|| CoreError::InvalidValue("Attach to FM26 first".into()))?;
        let image = image(&driver)?;
        let today = read_today(&driver, &image)?;
        let record = self.verified_native_player(id)?;
        record.validate(&driver)?;
        let mut changed = false;
        if let Some((uid, action)) = edit {
            if uid != record.uid {
                return Err(CoreError::InvalidValue("Player identity changed. Read the player again".into()));
            }
            changed = apply_welfare(&driver, &image, actual(&record), today, action)?;
        }
        Ok((record.uid, changed, read_welfare(&driver, &image, actual(&record), today)?))
    }
}
