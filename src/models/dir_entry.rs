use super::FileType;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeMode {
    Allocated,
    Logical,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct DiskUsage {
    pub logical: u64,
    pub allocated: u64,
    pub duplicate: bool,
}

impl DiskUsage {
    pub fn size(self, mode: SizeMode) -> u64 {
        match mode {
            SizeMode::Allocated => self.allocated,
            SizeMode::Logical => self.logical,
        }
    }

    pub fn sparse(self) -> bool {
        self.logical.saturating_sub(self.allocated) >= 4096
            && u128::from(self.allocated) * 10 <= u128::from(self.logical) * 9
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProcessMemory {
    pub pid: u32,
    pub name: String,
    pub rss: u64,
    pub power: Option<u64>,
    pub swap: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirEntry {
    pub usage: DiskUsage,
    pub process: Option<Box<ProcessMemory>>,
    pub path: PathBuf,
    pub total_size: u64,
    pub temp_size: u64,
    pub real_size: u64,
    pub file_type: FileType,
    pub children: Option<Vec<DirEntry>>,
    pub is_dir: bool,
}

impl DirEntry {
    pub fn new(path: PathBuf, is_dir: bool) -> Self {
        Self {
            usage: DiskUsage::default(),
            process: None,
            path,
            total_size: 0,
            temp_size: 0,
            real_size: 0,
            file_type: FileType::Real,
            children: if is_dir { Some(Vec::new()) } else { None },
            is_dir,
        }
    }

    pub fn with_size(mut self, size: u64, is_temp: bool) -> Self {
        self.usage = DiskUsage {
            allocated: size,
            logical: size,
            duplicate: false,
        };
        self.total_size = size;
        if is_temp {
            self.temp_size = size;
            self.file_type = FileType::Temporary;
        } else {
            self.real_size = size;
            self.file_type = FileType::Real;
        }
        self
    }

    pub fn add_child(&mut self, child: DirEntry) {
        if let Some(ref mut children) = self.children {
            self.usage.logical = self.usage.logical.saturating_add(child.usage.logical);
            if !child.usage.duplicate {
                self.usage.allocated = self.usage.allocated.saturating_add(child.usage.allocated);
                self.real_size = self.real_size.saturating_add(child.real_size);
                self.temp_size = self.temp_size.saturating_add(child.temp_size);
            }
            self.total_size = self.usage.allocated;
            children.push(child);
        }
    }

    pub fn set_mode(&mut self, mode: SizeMode) {
        self.total_size = self.usage.size(mode);
        if let Some(children) = &mut self.children {
            self.real_size = 0;
            self.temp_size = 0;
            for child in children {
                child.set_mode(mode);
                if mode == SizeMode::Allocated && child.usage.duplicate {
                    continue;
                }
                self.real_size = self.real_size.saturating_add(child.real_size);
                self.temp_size = self.temp_size.saturating_add(child.temp_size);
            }
            self.finalize();
        } else if self.file_type == FileType::Temporary {
            self.temp_size = self.total_size;
        } else {
            self.real_size = self.total_size;
        }
    }

    pub fn finalize(&mut self) {
        if self.is_dir {
            self.file_type = FileType::from_sizes(self.real_size, self.temp_size);
        }
        if let Some(ref mut children) = self.children {
            // Sort children by size (largest first)
            children.sort_by(|a, b| b.total_size.cmp(&a.total_size));
        }
    }

    pub fn name(&self) -> String {
        self.path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("/")
            .to_string()
    }

    pub fn file_count(&self) -> usize {
        if !self.is_dir {
            return 1;
        }
        self.children
            .as_ref()
            .map(|c| c.iter().map(|e| e.file_count()).sum())
            .unwrap_or(0)
    }

    pub fn dir_count(&self) -> usize {
        if !self.is_dir {
            return 0;
        }
        1 + self
            .children
            .as_ref()
            .map(|c| c.iter().map(|e| e.dir_count()).sum())
            .unwrap_or(0)
    }
}
