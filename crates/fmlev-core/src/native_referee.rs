//! Native referee and match official attributes, abilities, and European categories.
//!
//! Reconstructed directly from FM Studio 26 live memory layout:
//! - Current Ability: i16 at offset 284 (1..=200)
//! - Potential Ability: i16 at offset 286 (1..=200)
//! - Reputation: u16 at offset 288 (1..=10000)
//! - Allowing Flow: u8 at offset 290 (1..=20)
//! - Discipline: u8 at offset 291 (1..=20)
//! - Important Matches: u8 at offset 292 (1..=20)
//! - Pressure: u8 at offset 293 (1..=20)
//! - Refereeing: u8 at offset 294 (1..=20)
//! - Running Line: u8 at offset 295 (1..=20)
//! - Time Keeping: u8 at offset 296 (1..=20)
//! - Elite List: u8 at offset 297 (0 or 1)
//! - Continental: u8 at offset 298 (0 or 1)
//! - European Category: u8 at offset 299 (0=None, 1=Third, 2=Second, 3=First, 4=Elite)
//! - Unique ID: u32 at offset 324

use fmlev_mem::LinuxMemoryDriver;
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

fn invalid(message: &str) -> CoreError {
    CoreError::InvalidValue(message.to_owned())
}

pub const OFFSET_CURRENT_ABILITY: usize = 284;
pub const OFFSET_POTENTIAL_ABILITY: usize = 286;
pub const OFFSET_REPUTATION: usize = 288;
pub const OFFSET_ALLOWING_FLOW: usize = 290;
pub const OFFSET_DISCIPLINE: usize = 291;
pub const OFFSET_IMPORTANT_MATCHES: usize = 292;
pub const OFFSET_PRESSURE: usize = 293;
pub const OFFSET_REFEREEING: usize = 294;
pub const OFFSET_RUNNING_LINE: usize = 295;
pub const OFFSET_TIME_KEEPING: usize = 296;
pub const OFFSET_ELITE_LIST: usize = 297;
pub const OFFSET_CONTINENTAL: usize = 298;
pub const OFFSET_EUROPEAN_CATEGORY: usize = 299;
pub const OFFSET_UNIQUE_ID: usize = 324;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefereeDetails {
    pub address: usize,
    pub uid: u32,
    pub current_ability: i16,
    pub potential_ability: i16,
    pub reputation: u16,
    pub allowing_flow: u8,
    pub discipline: u8,
    pub important_matches: u8,
    pub pressure: u8,
    pub refereeing: u8,
    pub running_line: u8,
    pub time_keeping: u8,
    pub is_elite_list: bool,
    pub is_continental: bool,
    pub european_category: u8, // 0=None, 1=Third, 2=Second, 3=First, 4=Elite
}

impl RefereeDetails {
    pub fn read_from(driver: &LinuxMemoryDriver, address: usize) -> Result<Self> {
        if address <= 0x10000 {
            return Err(invalid("Invalid referee address"));
        }
        let uid = driver.read::<u32>(address + OFFSET_UNIQUE_ID).unwrap_or(0);
        let ca = driver.read::<i16>(address + OFFSET_CURRENT_ABILITY)?;
        let pa = driver.read::<i16>(address + OFFSET_POTENTIAL_ABILITY)?;
        let rep = driver.read::<u16>(address + OFFSET_REPUTATION)?;
        let flow = driver.read::<u8>(address + OFFSET_ALLOWING_FLOW)?;
        let disc = driver.read::<u8>(address + OFFSET_DISCIPLINE)?;
        let imp = driver.read::<u8>(address + OFFSET_IMPORTANT_MATCHES)?;
        let pres = driver.read::<u8>(address + OFFSET_PRESSURE)?;
        let ref_attr = driver.read::<u8>(address + OFFSET_REFEREEING)?;
        let line = driver.read::<u8>(address + OFFSET_RUNNING_LINE)?;
        let time = driver.read::<u8>(address + OFFSET_TIME_KEEPING)?;
        let elite = driver.read::<u8>(address + OFFSET_ELITE_LIST).unwrap_or(0) != 0;
        let cont = driver.read::<u8>(address + OFFSET_CONTINENTAL).unwrap_or(0) != 0;
        let euro = driver.read::<u8>(address + OFFSET_EUROPEAN_CATEGORY).unwrap_or(0);

        Ok(Self {
            address,
            uid,
            current_ability: ca,
            potential_ability: pa,
            reputation: rep,
            allowing_flow: flow,
            discipline: disc,
            important_matches: imp,
            pressure: pres,
            refereeing: ref_attr,
            running_line: line,
            time_keeping: time,
            is_elite_list: elite,
            is_continental: cont,
            european_category: euro,
        })
    }

    pub fn write_to(&self, driver: &LinuxMemoryDriver) -> Result<()> {
        if self.address <= 0x10000 {
            return Err(invalid("Invalid referee address"));
        }
        let ca = self.current_ability.clamp(1, 200);
        let pa = self.potential_ability.clamp(1, 200);
        let rep = self.reputation.min(10000);

        driver.write::<i16>(self.address + OFFSET_CURRENT_ABILITY, &ca)?;
        driver.write::<i16>(self.address + OFFSET_POTENTIAL_ABILITY, &pa)?;
        driver.write::<u16>(self.address + OFFSET_REPUTATION, &rep)?;

        driver.write::<u8>(self.address + OFFSET_ALLOWING_FLOW, &self.allowing_flow.clamp(1, 20))?;
        driver.write::<u8>(self.address + OFFSET_DISCIPLINE, &self.discipline.clamp(1, 20))?;
        driver.write::<u8>(self.address + OFFSET_IMPORTANT_MATCHES, &self.important_matches.clamp(1, 20))?;
        driver.write::<u8>(self.address + OFFSET_PRESSURE, &self.pressure.clamp(1, 20))?;
        driver.write::<u8>(self.address + OFFSET_REFEREEING, &self.refereeing.clamp(1, 20))?;
        driver.write::<u8>(self.address + OFFSET_RUNNING_LINE, &self.running_line.clamp(1, 20))?;
        driver.write::<u8>(self.address + OFFSET_TIME_KEEPING, &self.time_keeping.clamp(1, 20))?;

        driver.write::<u8>(self.address + OFFSET_ELITE_LIST, &if self.is_elite_list { 1 } else { 0 })?;
        driver.write::<u8>(self.address + OFFSET_CONTINENTAL, &if self.is_continental { 1 } else { 0 })?;
        driver.write::<u8>(self.address + OFFSET_EUROPEAN_CATEGORY, &self.european_category.min(4))?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_referee_read_write_roundtrip() {
        let driver = LinuxMemoryDriver::new(std::process::id() as i32);
        let mut buffer = vec![0u8; 400];
        let address = buffer.as_mut_ptr() as usize;

        let referee = RefereeDetails {
            address,
            uid: 12345,
            current_ability: 180,
            potential_ability: 195,
            reputation: 9200,
            allowing_flow: 17,
            discipline: 18,
            important_matches: 19,
            pressure: 16,
            refereeing: 19,
            running_line: 18,
            time_keeping: 20,
            is_elite_list: true,
            is_continental: true,
            european_category: 4,
        };

        referee.write_to(&driver).unwrap();
        driver.write::<u32>(address + OFFSET_UNIQUE_ID, &12345).unwrap();

        let read = RefereeDetails::read_from(&driver, address).unwrap();
        assert_eq!(read.current_ability, 180);
        assert_eq!(read.potential_ability, 195);
        assert_eq!(read.reputation, 9200);
        assert_eq!(read.allowing_flow, 17);
        assert_eq!(read.discipline, 18);
        assert!(read.is_elite_list);
        assert_eq!(read.european_category, 4);
    }
}
