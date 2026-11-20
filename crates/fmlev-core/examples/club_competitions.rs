//! Read-only: lists the competitions linked to clubs by id, with membership proof and stage gate state.
//! Usage: cargo run --release -p fmlev-core --example club_competitions -- <club_id>...
use fmlev_core::native_club::NativeClubRecord;
use fmlev_core::native_club_competitions::club_competitions;
use fmlev_core::native_registration::{read_gate_at, read_manager_bits};
use fmlev_mem::{find_fm_process, LinuxMemoryDriver};

fn main() -> fmlev_core::Result<()> {
    let pid = find_fm_process().map_err(|e| fmlev_core::CoreError::InvalidValue(e.to_string()))?.pid;
    let driver = LinuxMemoryDriver::new(pid);
    println!("manager flags {:#x}", read_manager_bits(&driver)?);
    for id in std::env::args().skip(1).filter_map(|v| v.parse::<i32>().ok()) {
        let record = NativeClubRecord::discover(&driver, id)?;
        println!("club {id} {:?}", record.read_name(&driver));
        for c in club_competitions(&driver, record.club)? {
            println!(
                "  {}/{} {:?} confirmed={} table={} links={:?} gate={:?}",
                c.comp_index, c.comp_uid, c.name, c.confirmed, c.in_league_table, c.team_links,
                read_gate_at(&driver, c.address).map_err(|e| e.to_string())
            );
        }
    }
    Ok(())
}
