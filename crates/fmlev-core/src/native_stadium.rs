//! Native stadium architecture, 8-stand inspection, pitch dimensions, and facilities.
//!
//! Reconstructed directly from FM Studio 26 live memory layout:
//! - Stadium pointer from team + 0x78 or club details.
//! - Stand array pointer at stadium + 32 (0x20): 8 stands x 8 bytes = 64 bytes.
//! - Capacities:
//!   - +124 (0x7c): Total capacity (u32)
//!   - +128 (0x80): Seating capacity (u32)
//!   - +132 (0x84): Used capacity (u32)
//!   - +136 (0x88): All-seater capacity (u32)
//!   - +140 (0x8c): Expansion capacity (u32)
//! - Coordinates:
//!   - +112 (0x70): Latitude (f32)
//!   - +116 (0x74): Longitude (f32)
//! - Pitch dimensions (tenths of a meter, u16):
//!   - +152: Pitch length
//!   - +154: Pitch width
//!   - +160: Min length, +162: Min width
//!   - +164: Max length, +166: Max width
//! - Pitch condition & facilities:
//!   - +168 (u8): Pitch condition (1..=20)
//!   - +170 (u8): Pitch state
//!   - +171 (u8): Pitch flags (1=extinct, 4=training ground, 0x40=ad hoardings)
//!   - +172 (u8): Pitch deterioration
//!   - +173 (u8): Pitch type
//!   - +174 (u8): Pitch recovery
//!   - +176 (u8): Stadium environment
//!   - +182 (u8): Coverage flags (1=covered, 2=undersoil heating, 0x40=retractable roof)

use fmlev_mem::LinuxMemoryDriver;
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

fn invalid(message: &str) -> CoreError {
    CoreError::InvalidValue(message.to_owned())
}

pub const STANDS_ARRAY_PTR_OFFSET: usize = 32;
pub const LATITUDE_OFFSET: usize = 112;
pub const LONGITUDE_OFFSET: usize = 116;
pub const TOTAL_CAP_OFFSET: usize = 124;
pub const SEATING_CAP_OFFSET: usize = 128;
pub const USED_CAP_OFFSET: usize = 132;
pub const ALL_SEATER_CAP_OFFSET: usize = 136;
pub const EXPANSION_CAP_OFFSET: usize = 140;

pub const PITCH_LENGTH_OFFSET: usize = 152;
pub const PITCH_WIDTH_OFFSET: usize = 154;
pub const MIN_PITCH_LENGTH_OFFSET: usize = 160;
pub const MIN_PITCH_WIDTH_OFFSET: usize = 162;
pub const MAX_PITCH_LENGTH_OFFSET: usize = 164;
pub const MAX_PITCH_WIDTH_OFFSET: usize = 166;

pub const PITCH_CONDITION_OFFSET: usize = 168;
pub const PITCH_STATE_OFFSET: usize = 170;
pub const PITCH_FLAGS_OFFSET: usize = 171;
pub const PITCH_DETERIORATION_OFFSET: usize = 172;
pub const PITCH_TYPE_OFFSET: usize = 173;
pub const PITCH_RECOVERY_OFFSET: usize = 174;
pub const STADIUM_ENV_OFFSET: usize = 176;
pub const FACILITY_FLAGS_OFFSET: usize = 182;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StadiumStand {
    pub index: usize,
    pub name: String,
    pub cardinal_label: String,
    pub is_corner: bool,
    pub capacity: u32,
    pub age: u8,
    pub condition: u8,
    pub is_in_use: bool,
    pub is_seated: bool,
    pub has_tunnel: bool,
    pub has_roof: bool,
    pub has_roof_support: bool,
    pub is_temporarily_closed: bool,
    pub is_under_construction: bool,
}

impl StadiumStand {
    pub fn build_flags_byte(&self) -> u8 {
        let mut b = 0u8;
        if self.is_in_use { b |= 1; }
        if self.is_seated { b |= 2; }
        if self.has_tunnel { b |= 4; }
        if self.has_roof { b |= 8; }
        if self.has_roof_support { b |= 0x10; }
        if self.is_temporarily_closed { b |= 0x20; }
        if self.is_under_construction { b |= 0x40; }
        b
    }

    pub fn from_raw_bytes(index: usize, buffer: &[u8]) -> Option<Self> {
        if buffer.len() < 8 {
            return None;
        }
        let (name, cardinal_label, is_corner) = match index {
            0 => ("Top Stand", "North Stand", false),
            1 => ("Top Right Stand", "North-East Corner", true),
            2 => ("Right Stand", "West Stand", false),
            3 => ("Bottom Right Stand", "South-East Corner", true),
            4 => ("Bottom Stand", "East Stand", false),
            5 => ("Bottom Left Stand", "South-West Corner", true),
            6 => ("Left Stand", "South Stand", false),
            7 => ("Top Left Stand", "North-West Corner", true),
            _ => ("Stand", "Section", false),
        };

        let capacity = u32::from_le_bytes(buffer[0..4].try_into().ok()?);
        let age = buffer[4];
        let condition = buffer[6];
        let flags = buffer[7];

        Some(Self {
            index,
            name: name.to_string(),
            cardinal_label: cardinal_label.to_string(),
            is_corner,
            capacity,
            age,
            condition,
            is_in_use: (flags & 1) != 0,
            is_seated: (flags & 2) != 0,
            has_tunnel: (flags & 4) != 0,
            has_roof: (flags & 8) != 0,
            has_roof_support: (flags & 0x10) != 0,
            is_temporarily_closed: (flags & 0x20) != 0,
            is_under_construction: (flags & 0x40) != 0,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NativeStadiumData {
    pub address: usize,
    pub total_capacity: u32,
    pub seating_capacity: u32,
    pub used_capacity: u32,
    pub all_seater_capacity: u32,
    pub expansion_capacity: u32,
    pub latitude: f32,
    pub longitude: f32,
    pub pitch_length_meters: f32,
    pub pitch_width_meters: f32,
    pub min_pitch_length: f32,
    pub min_pitch_width: f32,
    pub max_pitch_length: f32,
    pub max_pitch_width: f32,
    pub pitch_condition: u8,
    pub pitch_state: u8,
    pub pitch_type: u8,
    pub pitch_recovery: u8,
    pub pitch_deterioration: u8,
    pub is_extinct: bool,
    pub is_training_ground: bool,
    pub digital_ad_hoardings: bool,
    pub is_covered: bool,
    pub undersoil_heating: bool,
    pub retractable_roof: bool,
    pub stands: Vec<StadiumStand>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeStadiumRecord {
    pub pid: i32,
    pub address: usize,
}

impl NativeStadiumRecord {
    pub fn new(pid: i32, address: usize) -> Result<Self> {
        if address <= 0x10000 {
            return Err(invalid("Invalid stadium pointer"));
        }
        Ok(Self { pid, address })
    }

    pub fn stands_base(&self, driver: &LinuxMemoryDriver) -> Result<usize> {
        let p = driver.read_ptr(self.address + STANDS_ARRAY_PTR_OFFSET)?;
        if p > 0x10000 && p < 0x7fff_ffff_ffff {
            return Ok(p);
        }
        let indirect = driver.read_ptr(self.address)?;
        if indirect > 0x10000 && indirect < 0x7fff_ffff_ffff {
            let p2 = driver.read_ptr(indirect + STANDS_ARRAY_PTR_OFFSET)?;
            if p2 > 0x10000 && p2 < 0x7fff_ffff_ffff {
                return Ok(p2);
            }
        }
        Err(invalid("Stadium stands base address could not be resolved"))
    }

    pub fn read_stands(&self, driver: &LinuxMemoryDriver) -> Result<Vec<StadiumStand>> {
        let base = self.stands_base(driver)?;
        let mut raw = [0u8; 64];
        driver.read_bytes(base, &mut raw)?;
        let mut stands = Vec::with_capacity(8);
        for i in 0..8 {
            let slice = &raw[i * 8..(i + 1) * 8];
            if let Some(stand) = StadiumStand::from_raw_bytes(i, slice) {
                stands.push(stand);
            }
        }
        Ok(stands)
    }

    pub fn write_stand(&self, driver: &LinuxMemoryDriver, stand: &StadiumStand) -> Result<()> {
        if stand.index >= 8 {
            return Err(invalid("Stand index must be between 0 and 7"));
        }
        let base = self.stands_base(driver)?;
        let addr = base + stand.index * 8;
        driver.write::<u32>(addr, &stand.capacity)?;
        driver.write::<u8>(addr + 4, &stand.age)?;
        driver.write::<u8>(addr + 6, &stand.condition)?;
        driver.write::<u8>(addr + 7, &stand.build_flags_byte())?;
        Ok(())
    }

    pub fn write_all_stands(&self, driver: &LinuxMemoryDriver, stands: &[StadiumStand]) -> Result<()> {
        for stand in stands {
            self.write_stand(driver, stand)?;
        }
        Ok(())
    }

    pub fn read_stadium_data(&self, driver: &LinuxMemoryDriver) -> Result<NativeStadiumData> {
        let total_capacity = driver.read::<u32>(self.address + TOTAL_CAP_OFFSET).unwrap_or(0);
        let seating_capacity = driver.read::<u32>(self.address + SEATING_CAP_OFFSET).unwrap_or(0);
        let used_capacity = driver.read::<u32>(self.address + USED_CAP_OFFSET).unwrap_or(0);
        let all_seater_capacity = driver.read::<u32>(self.address + ALL_SEATER_CAP_OFFSET).unwrap_or(0);
        let expansion_capacity = driver.read::<u32>(self.address + EXPANSION_CAP_OFFSET).unwrap_or(0);

        let latitude = driver.read::<f32>(self.address + LATITUDE_OFFSET).unwrap_or(0.0);
        let longitude = driver.read::<f32>(self.address + LONGITUDE_OFFSET).unwrap_or(0.0);

        let p_len = driver.read::<u16>(self.address + PITCH_LENGTH_OFFSET).unwrap_or(0);
        let p_wid = driver.read::<u16>(self.address + PITCH_WIDTH_OFFSET).unwrap_or(0);
        let min_l = driver.read::<u16>(self.address + MIN_PITCH_LENGTH_OFFSET).unwrap_or(0);
        let min_w = driver.read::<u16>(self.address + MIN_PITCH_WIDTH_OFFSET).unwrap_or(0);
        let max_l = driver.read::<u16>(self.address + MAX_PITCH_LENGTH_OFFSET).unwrap_or(0);
        let max_w = driver.read::<u16>(self.address + MAX_PITCH_WIDTH_OFFSET).unwrap_or(0);

        let pitch_condition = driver.read::<u8>(self.address + PITCH_CONDITION_OFFSET).unwrap_or(0);
        let pitch_state = driver.read::<u8>(self.address + PITCH_STATE_OFFSET).unwrap_or(0);
        let p_flags = driver.read::<u8>(self.address + PITCH_FLAGS_OFFSET).unwrap_or(0);
        let pitch_deterioration = driver.read::<u8>(self.address + PITCH_DETERIORATION_OFFSET).unwrap_or(0);
        let pitch_type = driver.read::<u8>(self.address + PITCH_TYPE_OFFSET).unwrap_or(0);
        let pitch_recovery = driver.read::<u8>(self.address + PITCH_RECOVERY_OFFSET).unwrap_or(0);
        let f_flags = driver.read::<u8>(self.address + FACILITY_FLAGS_OFFSET).unwrap_or(0);

        let stands = self.read_stands(driver).unwrap_or_default();

        Ok(NativeStadiumData {
            address: self.address,
            total_capacity,
            seating_capacity,
            used_capacity,
            all_seater_capacity,
            expansion_capacity,
            latitude,
            longitude,
            pitch_length_meters: f32::from(p_len) / 10.0,
            pitch_width_meters: f32::from(p_wid) / 10.0,
            min_pitch_length: f32::from(min_l) / 10.0,
            min_pitch_width: f32::from(min_w) / 10.0,
            max_pitch_length: f32::from(max_l) / 10.0,
            max_pitch_width: f32::from(max_w) / 10.0,
            pitch_condition,
            pitch_state,
            pitch_type,
            pitch_recovery,
            pitch_deterioration,
            is_extinct: (p_flags & 1) != 0,
            is_training_ground: (p_flags & 4) != 0,
            digital_ad_hoardings: (p_flags & 0x40) != 0,
            is_covered: (f_flags & 1) != 0,
            undersoil_heating: (f_flags & 2) != 0,
            retractable_roof: (f_flags & 0x40) != 0,
            stands,
        })
    }

    pub fn write_stadium_data(&self, driver: &LinuxMemoryDriver, data: &NativeStadiumData) -> Result<()> {
        if data.total_capacity > 0 {
            driver.write::<u32>(self.address + TOTAL_CAP_OFFSET, &data.total_capacity)?;
        }
        if data.seating_capacity > 0 {
            driver.write::<u32>(self.address + SEATING_CAP_OFFSET, &data.seating_capacity)?;
        }
        if data.used_capacity > 0 {
            driver.write::<u32>(self.address + USED_CAP_OFFSET, &data.used_capacity)?;
        }
        if data.all_seater_capacity > 0 {
            driver.write::<u32>(self.address + ALL_SEATER_CAP_OFFSET, &data.all_seater_capacity)?;
        }
        if data.expansion_capacity > 0 {
            driver.write::<u32>(self.address + EXPANSION_CAP_OFFSET, &data.expansion_capacity)?;
        }

        if data.latitude != 0.0 {
            driver.write::<f32>(self.address + LATITUDE_OFFSET, &data.latitude)?;
        }
        if data.longitude != 0.0 {
            driver.write::<f32>(self.address + LONGITUDE_OFFSET, &data.longitude)?;
        }

        if data.pitch_length_meters > 0.0 {
            let tenths = (data.pitch_length_meters * 10.0).round() as u16;
            driver.write::<u16>(self.address + PITCH_LENGTH_OFFSET, &tenths)?;
        }
        if data.pitch_width_meters > 0.0 {
            let tenths = (data.pitch_width_meters * 10.0).round() as u16;
            driver.write::<u16>(self.address + PITCH_WIDTH_OFFSET, &tenths)?;
        }
        if data.pitch_condition > 0 {
            driver.write::<u8>(self.address + PITCH_CONDITION_OFFSET, &data.pitch_condition)?;
        }

        let mut p_flags = driver.read::<u8>(self.address + PITCH_FLAGS_OFFSET).unwrap_or(0);
        if data.is_extinct { p_flags |= 1; } else { p_flags &= !1; }
        if data.is_training_ground { p_flags |= 4; } else { p_flags &= !4; }
        if data.digital_ad_hoardings { p_flags |= 0x40; } else { p_flags &= !0x40; }
        driver.write::<u8>(self.address + PITCH_FLAGS_OFFSET, &p_flags)?;

        let mut f_flags = driver.read::<u8>(self.address + FACILITY_FLAGS_OFFSET).unwrap_or(0);
        if data.is_covered { f_flags |= 1; } else { f_flags &= !1; }
        if data.undersoil_heating { f_flags |= 2; } else { f_flags &= !2; }
        if data.retractable_roof { f_flags |= 0x40; } else { f_flags &= !0x40; }
        driver.write::<u8>(self.address + FACILITY_FLAGS_OFFSET, &f_flags)?;

        if !data.stands.is_empty() {
            self.write_all_stands(driver, &data.stands)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stadium_stand_flags_roundtrip() {
        let stand = StadiumStand {
            index: 0,
            name: "North Stand".into(),
            cardinal_label: "North Stand".into(),
            is_corner: false,
            capacity: 25000,
            age: 12,
            condition: 18,
            is_in_use: true,
            is_seated: true,
            has_tunnel: true,
            has_roof: true,
            has_roof_support: false,
            is_temporarily_closed: false,
            is_under_construction: false,
        };
        let b = stand.build_flags_byte();
        assert_eq!(b, 1 | 2 | 4 | 8);

        let mut buffer = [0u8; 8];
        buffer[0..4].copy_from_slice(&25000u32.to_le_bytes());
        buffer[4] = 12;
        buffer[6] = 18;
        buffer[7] = b;

        let parsed = StadiumStand::from_raw_bytes(0, &buffer).unwrap();
        assert_eq!(parsed.capacity, 25000);
        assert_eq!(parsed.age, 12);
        assert_eq!(parsed.condition, 18);
        assert!(parsed.is_in_use);
        assert!(parsed.is_seated);
        assert!(parsed.has_tunnel);
        assert!(parsed.has_roof);
        assert!(!parsed.has_roof_support);
    }
}
