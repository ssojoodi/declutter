use anyhow::Result;
use declutter::models::DirEntry;
use std::time::Duration;

pub const INITIAL_WINDOW: Duration = Duration::from_secs(5);
pub const REFRESH_WINDOW: Duration = Duration::from_secs(3);

#[cfg(target_os = "linux")]
#[path = "process_memory/linux.rs"]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::sample;

#[cfg(not(target_os = "linux"))]
pub fn sample(_: Duration) -> Result<DirEntry> {
    anyhow::bail!("Process memory sampling is available on Linux")
}

#[cfg(target_os = "linux")]
pub use linux::power;

#[cfg(not(target_os = "linux"))]
pub fn power(_: Duration) -> Result<(DirEntry, bool)> {
    anyhow::bail!("Process power sampling is available on Linux")
}
