//! Native city coordinates, altitude, inhabitants, and attraction.
//!
//! Reconstructed directly from FM Studio 26 live memory layout:
//! - Altitude: f32 at offset 68
//! - Latitude: f32 at offset 72
//! - Longitude: f32 at offset 76
//! - Inhabitants: i8 at offset 82
//! - Attraction: i8 at offset 84
//! - Unique ID: u32 at offset 12

use fmlev_mem::LinuxMemoryDriver;
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

fn invalid(message: &str) -> CoreError {
    CoreError::InvalidValue(message.to_owned())
}

pub const CITY_ALTITUDE_OFFSET: usize = 68;
pub const CITY_LATITUDE_OFFSET: usize = 72;
pub const CITY_LONGITUDE_OFFSET: usize = 76;
pub const CITY_INHABITANTS_OFFSET: usize = 82;
pub const CITY_ATTRACTION_OFFSET: usize = 84;
pub const CITY_UID_OFFSET: usize = 12;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CityDetails {
    pub address: usize,
    pub uid: u32,
    pub altitude: f32,
    pub latitude: f32,
    pub longitude: f32,
    pub inhabitants: i8,
    pub attraction: i8,
}

impl CityDetails {
    pub fn read_from(driver: &LinuxMemoryDriver, address: usize) -> Result<Self> {
        if address <= 0x10000 {
            return Err(invalid("Invalid city address"));
        }
        let uid = driver.read::<u32>(address + CITY_UID_OFFSET).unwrap_or(0);
        let altitude = driver.read::<f32>(address + CITY_ALTITUDE_OFFSET)?;
        let latitude = driver.read::<f32>(address + CITY_LATITUDE_OFFSET)?;
        let longitude = driver.read::<f32>(address + CITY_LONGITUDE_OFFSET)?;
        let inhabitants = driver.read::<i8>(address + CITY_INHABITANTS_OFFSET)?;
        let attraction = driver.read::<i8>(address + CITY_ATTRACTION_OFFSET)?;

        Ok(Self {
            address,
            uid,
            altitude,
            latitude,
            longitude,
            inhabitants,
            attraction,
        })
    }

    pub fn write_to(&self, driver: &LinuxMemoryDriver) -> Result<()> {
        if self.address <= 0x10000 {
            return Err(invalid("Invalid city address"));
        }
        driver.write::<f32>(self.address + CITY_ALTITUDE_OFFSET, &self.altitude)?;
        driver.write::<f32>(self.address + CITY_LATITUDE_OFFSET, &self.latitude)?;
        driver.write::<f32>(self.address + CITY_LONGITUDE_OFFSET, &self.longitude)?;
        driver.write::<i8>(self.address + CITY_INHABITANTS_OFFSET, &self.inhabitants)?;
        driver.write::<i8>(self.address + CITY_ATTRACTION_OFFSET, &self.attraction)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_city_read_write_roundtrip() {
        let driver = LinuxMemoryDriver::new(std::process::id() as i32);
        let mut buffer = vec![0u8; 200];
        let address = buffer.as_mut_ptr() as usize;

        let city = CityDetails {
            address,
            uid: 789,
            altitude: 125.5,
            latitude: 51.5074,
            longitude: -0.1278,
            inhabitants: 85,
            attraction: 18,
        };

        city.write_to(&driver).unwrap();
        driver.write::<u32>(address + CITY_UID_OFFSET, &789).unwrap();

        let read = CityDetails::read_from(&driver, address).unwrap();
        assert_eq!(read.uid, 789);
        assert!((read.altitude - 125.5).abs() < 0.001);
        assert!((read.latitude - 51.5074).abs() < 0.001);
        assert!((read.longitude - (-0.1278)).abs() < 0.001);
        assert_eq!(read.inhabitants, 85);
        assert_eq!(read.attraction, 18);
    }
}
