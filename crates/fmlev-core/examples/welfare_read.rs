//! Read-only: injuries, fitness and open concerns of players by index.
//! Usage: cargo run --release -p fmlev-core --example welfare_read -- <player index>...
use fmlev_core::native_player::NativePlayerRecord;
use fmlev_core::native_rtti::ModuleImage;
use fmlev_core::native_transfer::ACTUAL_PLAYER_OFFSET;
use fmlev_core::native_welfare::{read_today, read_welfare};
use fmlev_mem::{find_fm_process, LinuxMemoryDriver};

fn main() -> fmlev_core::Result<()> {
    let error = |m: String| fmlev_core::CoreError::InvalidValue(m);
    let driver = LinuxMemoryDriver::new(find_fm_process().map_err(|e| error(e.to_string()))?.pid);
    let image = ModuleImage::discover(&driver)?.ok_or_else(|| error("game_plugin.dll is not mapped".into()))?;
    let today = read_today(&driver, &image)?;
    for id in std::env::args().skip(1).filter_map(|v| v.parse::<i32>().ok()) {
        let record = NativePlayerRecord::discover_by_index(&driver, id)?;
        println!("{id} {:?}\n  {:?}", record.name(&driver), read_welfare(&driver, &image, record.address() - ACTUAL_PLAYER_OFFSET, today));
    }
    Ok(())
}
