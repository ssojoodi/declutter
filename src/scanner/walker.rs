use anyhow::Result;
use jwalk::WalkDirGeneric;
use std::path::Path;

use super::classifier::Classifier;
use super::size_calculator::{file_info, FileInfo};
use crate::config::Config;
use crate::models::DirEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CachePolicy {
    Normal,
    Refresh,
    Bypass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanSource {
    Fresh,
    Cached(i64),
    Uncached,
}

impl ScanSource {
    pub fn label(self) -> String {
        match self {
            Self::Fresh => "Fresh".into(),
            Self::Uncached => "Uncached".into(),
            Self::Cached(time) => {
                let seconds = (super::cache::now() - time).max(0) / 1000;
                if seconds < 60 {
                    format!("Cached {seconds}s ago")
                } else {
                    format!("Cached {}m ago", seconds / 60)
                }
            }
        }
    }
}

pub struct Scanner {
    config: Config,
    classifier: Classifier,
}

impl Scanner {
    pub fn new(config: Config) -> Self {
        let classifier = Classifier::new(&config.temp_patterns);
        Self { config, classifier }
    }

    pub fn scan(&self, root: &Path) -> Result<DirEntry> {
        self.scan_with_progress(root, |_| {})
    }

    /// Report the first two directory levels as the index advances through them.
    pub fn scan_with_progress(
        &self,
        root: &Path,
        on_folder: impl FnMut(&Path),
    ) -> Result<DirEntry> {
        self.walk(root, None, on_folder)
    }

    pub fn cached_scan_with_progress(
        &self,
        root: &Path,
        on_folder: impl FnMut(&Path),
    ) -> Result<DirEntry> {
        self.scan_with_policy(root, CachePolicy::Normal, on_folder)
            .map(|(tree, _)| tree)
    }

    pub fn scan_with_policy(
        &self,
        root: &Path,
        policy: CachePolicy,
        on_folder: impl FnMut(&Path),
    ) -> Result<(DirEntry, ScanSource)> {
        let root = root.canonicalize()?;
        self.scan_at(
            &root,
            super::cache::directory().as_deref(),
            policy,
            on_folder,
        )
    }

    #[cfg(test)]
    pub(super) fn scan_using_cache(
        &self,
        root: &Path,
        directory: &Path,
        on_folder: impl FnMut(&Path),
    ) -> Result<DirEntry> {
        self.scan_at(root, Some(directory), CachePolicy::Normal, on_folder)
            .map(|(tree, _)| tree)
    }

    pub(super) fn scan_at(
        &self,
        root: &Path,
        directory: Option<&Path>,
        policy: CachePolicy,
        on_folder: impl FnMut(&Path),
    ) -> Result<(DirEntry, ScanSource)> {
        let excluded = directory
            .map(|dir| dir.canonicalize().unwrap_or_else(|_| dir.to_owned()))
            .filter(|dir| !root.starts_with(dir));
        let mut cache = if policy == CachePolicy::Bypass {
            None
        } else {
            excluded
                .as_deref()
                .and_then(|dir| super::cache::prepare_directory(dir).ok())
                .and_then(|dir| super::cache::Cache::open(&dir, &self.config).ok())
        };
        if policy == CachePolicy::Normal {
            if let Some(cache) = &mut cache {
                if let Ok(Some((tree, time))) = cache.snapshot(root, super::cache::now()) {
                    return Ok((tree, ScanSource::Cached(time)));
                }
            }
        }
        let tree = self.walk(root, excluded, on_folder)?;
        let saved = cache.is_some_and(|mut cache| {
            cache
                .save(&tree, super::cache::now(), policy == CachePolicy::Refresh)
                .is_ok()
        });
        Ok((
            tree,
            if saved {
                ScanSource::Fresh
            } else {
                ScanSource::Uncached
            },
        ))
    }

    fn walk(
        &self,
        root: &Path,
        excluded: Option<std::path::PathBuf>,
        mut on_folder: impl FnMut(&Path),
    ) -> Result<DirEntry> {
        let walk = WalkDirGeneric::<((), FileInfo)>::new(root)
            .max_depth(self.config.performance.max_depth)
            .parallelism(jwalk::Parallelism::RayonNewPool(
                self.config.performance.parallelism,
            ))
            .skip_hidden(false)
            .process_read_dir(move |_, parent, _, children| {
                if let Some(dir) = &excluded {
                    if dir.parent() == Some(parent) {
                        children.retain(|entry| {
                            entry
                                .as_ref()
                                .map_or(true, |e| Some(e.file_name()) != dir.file_name())
                        });
                    }
                }
                for entry in children.iter_mut().flatten() {
                    if !entry.file_type().is_dir() {
                        entry.client_state = file_info(&entry.path());
                    }
                }
            });

        // jwalk yields depth-first, even when workers read directories concurrently.
        // Keep only unfinished ancestors alongside the tree itself.
        let mut seen = std::collections::HashSet::new();
        let mut open: Vec<(DirEntry, bool)> = Vec::new();
        for entry in walk.into_iter().flatten() {
            while open.len() > entry.depth() {
                let (mut child, _) = open.pop().unwrap();
                child.finalize();
                open.last_mut().unwrap().0.add_child(child);
            }

            let path = entry.path();
            let is_temp = match open.last() {
                Some((_, inherited)) => *inherited || self.classifier.matches_name(&path),
                None => self.classifier.is_temporary(&path),
            };
            let mut node = DirEntry::new(path, entry.file_type().is_dir());
            if node.is_dir {
                if (1..=2).contains(&entry.depth()) {
                    on_folder(&node.path);
                }
                open.push((node, is_temp));
            } else {
                let mut usage = entry.client_state.usage;
                usage.duplicate = entry.client_state.link.is_some_and(|id| !seen.insert(id));
                node = node.with_size(usage.allocated, is_temp);
                node.usage = usage;
                node.finalize();
                match open.last_mut() {
                    Some((parent, _)) => parent.add_child(node),
                    None => return Ok(node),
                }
            }
        }

        while let Some((mut node, _)) = open.pop() {
            node.finalize();
            match open.last_mut() {
                Some((parent, _)) => parent.add_child(node),
                None => return Ok(node),
            }
        }
        anyhow::bail!("Failed to scan root directory {}", root.display())
    }
}
