use anyhow::Result;
use declutter::models::DirEntry;
use std::time::Duration;

pub const WINDOW: Duration = Duration::from_secs(10);

#[cfg(target_os = "linux")]
#[path = "process_memory/linux.rs"]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::sample;

#[cfg(not(target_os = "linux"))]
pub fn sample(_: Duration) -> Result<DirEntry> {
    anyhow::bail!("Process memory sampling is available on Linux")
}
