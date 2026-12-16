use crate::models::dir_entry::DiskUsage;
use std::{fs, path::Path};

#[derive(Clone, Default, Debug)]
pub(super) struct FileInfo {
    pub usage: DiskUsage,
    pub link: Option<(u64, u64)>,
}

pub(super) fn file_info(path: &Path) -> FileInfo {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return FileInfo::default();
    };
    let logical = metadata.len();
    #[cfg(unix)]
    let (allocated, link) = {
        use std::os::unix::fs::MetadataExt;
        (
            metadata.blocks().saturating_mul(512),
            (metadata.nlink() > 1).then(|| (metadata.dev(), metadata.ino())),
        )
    };
    #[cfg(not(unix))]
    let (allocated, link) = (logical, None);
    FileInfo {
        usage: DiskUsage {
            logical,
            allocated,
            duplicate: false,
        },
        link,
    }
}

pub fn calculate_file_size(path: &Path) -> u64 {
    file_info(path).usage.allocated
}
