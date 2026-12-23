use super::*;
use crate::scanner::Scanner;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "declutter-test-{}-{}-{}",
            std::process::id(),
            now(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn warm_root_and_subfolder_round_trip_without_walking() {
    let f = Fixture::new();
    let root = &f.0;
    let directory = root.join("cache");
    let sub = root.join("photos");
    fs::create_dir_all(sub.join("empty")).unwrap();
    fs::write(sub.join(OsStr::from_bytes(b"raw\xff")), b"abcd").unwrap();
    fs::write(sub.join("work.tmp"), b"temporary data").unwrap();
    let scanner = Scanner::new(Config::default());
    let expected = scanner.scan(root).unwrap();
    let expected_sub = scanner.scan(&sub).unwrap();
    assert_eq!(
        expected,
        scanner.scan_using_cache(root, &directory, |_| {}).unwrap(),
    );
    fs::write(sub.join("new"), b"added after scan").unwrap();
    for (path, tree) in [(root, expected), (&sub, expected_sub)] {
        let warm = scanner
            .scan_using_cache(path, &directory, |_| panic!("unexpected walk"))
            .unwrap();
        assert_eq!(tree, warm);
    }
}

#[test]
fn expiry_uses_requested_subtree_count_and_scan_completion() {
    let f = Fixture::new();
    let mut cache = Cache::open(&f.0, &Config::default()).unwrap();
    let mut root = DirEntry::new(f.0.clone(), true);
    let scanned = 2 * MAX_AGE;
    for (count, ttl) in [(999, MINUTE), (1000, MINUTE), (1001, MAX_AGE)] {
        let mut sub = DirEntry::new(root.path.join(count.to_string()), true);
        for n in 0..count {
            sub.add_child(DirEntry::new(sub.path.join(n.to_string()), false));
        }
        root.add_child(sub);
        cache.store(&root, scanned).unwrap();
        let path = root.path.join(count.to_string());
        assert!(cache.load(&path, scanned + ttl - 1).unwrap().is_some());
        assert!(cache.load(&path, scanned + ttl).unwrap().is_none());
    }
    assert!(cache.load(&root.path, scanned + MINUTE).unwrap().is_some());
    assert!(cache
        .load(&root.path.join("999"), scanned + MINUTE)
        .unwrap()
        .is_none());
}

#[test]
fn limited_ancestor_and_changed_patterns_require_live_scans() {
    let f = Fixture::new();
    let cache = f.0.join("cache");
    let root = f.0.join("root");
    let sub = root.join("sub");
    fs::create_dir_all(sub.join("deep")).unwrap();
    fs::write(sub.join("deep/data"), b"abc").unwrap();
    let mut config = Config::default();
    config.performance.max_depth = 2;
    let scanner = Scanner::new(config.clone());
    assert_eq!(
        scanner
            .scan_using_cache(&root, &cache, |_| {})
            .unwrap()
            .file_count(),
        0
    );
    let full = scanner.scan_using_cache(&sub, &cache, |_| {}).unwrap();
    assert_eq!(
        full.real_size,
        crate::scanner::size_calculator::calculate_file_size(&sub.join("deep/data"))
    );
    config.temp_patterns.push("deep".into());
    assert_eq!(
        Scanner::new(config)
            .scan_using_cache(&sub, &cache, |_| {})
            .unwrap()
            .temp_size,
        crate::scanner::size_calculator::calculate_file_size(&sub.join("deep/data"))
    );
}

#[test]
fn newest_covering_scan_wins_and_failed_write_preserves_snapshot() {
    let f = Fixture::new();
    let mut cache = Cache::open(&f.0, &Config::default()).unwrap();
    let mut root = DirEntry::new(f.0.clone(), true);
    let mut sub = DirEntry::new(root.path.join("sub"), true);
    cache.store(&sub, 100).unwrap();
    sub.add_child(DirEntry::new(sub.path.join("new"), false));
    root.add_child(sub.clone());
    cache.store(&root, 200).unwrap();
    assert_eq!(cache.load(&sub.path, 300).unwrap().unwrap().file_count(), 1);
    sub.add_child(DirEntry::new(sub.path.join("newer"), false));
    cache.store(&sub, 400).unwrap();
    let stale = DirEntry::new(sub.path.clone(), true);
    cache.store(&stale, 250).unwrap();
    assert_eq!(cache.load(&sub.path, 401).unwrap().unwrap(), sub);
    // Duplicate names violate the unique index partway through replacement.
    sub.add_child(DirEntry::new(sub.path.join("newer"), false));
    assert!(cache.store(&sub, 450).is_err());
    assert_eq!(cache.load(&sub.path, 500).unwrap().unwrap().file_count(), 2);
}

#[test]
fn unreadable_cache_falls_back_to_live_tree() {
    let f = Fixture::new();
    let root = f.0.join("root");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("file"), b"abc").unwrap();
    let cache = f.0.join("cache");
    fs::create_dir(&cache).unwrap();
    fs::write(cache.join("trees.sqlite3"), b"invalid").unwrap();
    assert_eq!(
        Scanner::new(Config::default())
            .scan_using_cache(&root, &cache, |_| {})
            .unwrap()
            .total_size,
        crate::scanner::size_calculator::calculate_file_size(&root.join("file"))
    );
}

#[test]
fn symlinked_cache_directory_is_excluded_and_scanned_live_when_selected() {
    let f = Fixture::new();
    let root = f.0.join("project");
    let directory = root.join("cache");
    fs::create_dir_all(&directory).unwrap();
    let alias = f.0.join("alias");
    std::os::unix::fs::symlink(&directory, &alias).unwrap();
    let scanner = Scanner::new(Config::default());

    fs::write(directory.join("one"), b"a").unwrap();
    let inside = scanner
        .scan_using_cache(&directory, &alias, |_| {})
        .unwrap();
    assert_eq!(inside.file_count(), 1);
    assert!(!directory.join("trees.sqlite3").exists());

    fs::write(root.join("visible"), b"abc").unwrap();
    let parent = scanner.scan_using_cache(&root, &alias, |_| {}).unwrap();
    assert_eq!(parent.children.unwrap().len(), 1);
    assert_eq!(
        parent.total_size,
        crate::scanner::size_calculator::calculate_file_size(&root.join("visible"))
    );
    assert!(directory.join("trees.sqlite3").is_file());
}

#[test]
fn mixed_tree_preserves_both_sizes_and_counts_linked_blocks_once() {
    use crate::models::dir_entry::SizeMode;
    use std::os::unix::fs::MetadataExt;
    let f = Fixture::new();
    let root = f.0.join("root");
    let cache = f.0.join("cache");
    let nested = root.join("nested");
    fs::create_dir_all(&nested).unwrap();
    let normal = root.join("normal.bin");
    let sparse = root.join("image.tmp");
    let length = 10_u64 << 30;
    fs::write(&normal, vec![42; 65536]).unwrap();
    fs::hard_link(&normal, nested.join("alias")).unwrap();
    fs::File::create(&sparse).unwrap().set_len(length).unwrap();
    let blocks = |p: &Path| fs::metadata(p).unwrap().blocks() * 512;
    let allocated = blocks(&normal) + blocks(&sparse);
    let scanner = Scanner::new(Config::default());
    let mut tree = scanner.scan_using_cache(&root, &cache, |_| {}).unwrap();
    assert_eq!(tree.total_size, allocated);
    assert_eq!(tree.usage.logical, length + 2 * 65536);
    assert_eq!(tree.temp_size, blocks(&sparse));
    let children = tree.children.as_ref().unwrap();
    let image = children.iter().find(|e| e.path == sparse).unwrap();
    assert!(image.usage.sparse());
    assert!(image.total_size < length);
    assert!(!children
        .iter()
        .find(|e| e.path == normal)
        .unwrap()
        .usage
        .sparse());
    assert_eq!(
        tree,
        scanner
            .scan_using_cache(&root, &cache, |_| panic!("cache miss"))
            .unwrap()
    );
    let subtree = scanner.scan_using_cache(&nested, &cache, |_| {}).unwrap();
    assert_eq!(subtree.total_size, blocks(&normal));
    fs::remove_dir_all(&root).unwrap();
    tree.set_mode(SizeMode::Logical);
    assert_eq!(tree.temp_size, length);
    assert_eq!(tree.total_size, length + 2 * 65536);
    assert_eq!(tree.children.as_ref().unwrap()[0].path, sparse);
    tree.set_mode(SizeMode::Allocated);
    assert_eq!(tree.total_size, allocated);
}

#[test]
fn length_only_cache_is_rebuilt() {
    let f = Fixture::new();
    let db = Connection::open(f.0.join("trees.sqlite3")).unwrap();
    db.execute_batch(
        "CREATE TABLE scans(id INTEGER PRIMARY KEY);
        CREATE TABLE entries(scan INTEGER REFERENCES scans(id));
        INSERT INTO scans VALUES(1);
        INSERT INTO entries VALUES(1);
        PRAGMA user_version = 1;",
    )
    .unwrap();
    drop(db);
    let mut cache = Cache::open(&f.0, &Config::default()).unwrap();
    let tree = DirEntry::new(f.0.join("root"), true);
    cache.store(&tree, 100).unwrap();
    assert_eq!(cache.load(&tree.path, 101).unwrap(), Some(tree));
}

#[test]
fn bypass_neither_creates_nor_replaces_snapshots() {
    use crate::scanner::{CachePolicy::*, ScanSource::*};
    let f = Fixture::new();
    let root = f.0.join("folder");
    fs::create_dir(&root).unwrap();
    let dir = root.join("cache");
    let scanner = Scanner::new(Config::default());
    let scan = |policy| scanner.scan_at(&root, Some(&dir), policy, |_| {}).unwrap();
    assert_eq!(scan(Bypass).1, Uncached);
    assert!(!dir.exists());
    assert_eq!(scan(Normal).1, Fresh);
    let before = fs::read(dir.join("trees.sqlite3")).unwrap();
    fs::write(root.join("new"), b"changed").unwrap();
    let (tree, source) = scan(Bypass);
    assert_eq!(source, Uncached);
    assert_eq!(tree.file_count(), 1);
    assert_eq!(before, fs::read(dir.join("trees.sqlite3")).unwrap());
    let (tree, source) = scan(Normal);
    assert!(matches!(source, Cached(_)));
    assert_eq!(tree.file_count(), 0);
    assert_eq!(scan(Refresh).1, Fresh);
    assert_eq!(scan(Normal).0.file_count(), 1);
}

#[test]
fn refresh_invalidates_overlapping_snapshots_only() {
    use crate::scanner::{CachePolicy::*, ScanSource::*};
    let f = Fixture::new();
    let dir = f.0.join("cache");
    let root = f.0.join("root");
    let sub = root.join("sub");
    let deep = sub.join("deep");
    let peer = root.join("sub2");
    fs::create_dir_all(&deep).unwrap();
    fs::create_dir(&peer).unwrap();
    fs::write(deep.join("old"), b"data").unwrap();
    let scanner = Scanner::new(Config::default());
    let scan = |path: &Path, policy| scanner.scan_at(path, Some(&dir), policy, |_| {}).unwrap();
    for path in [&deep, &peer, &root] {
        assert_eq!(scan(path, Normal).1, Fresh);
    }
    fs::remove_file(deep.join("old")).unwrap();
    assert_eq!(scan(&sub, Normal).0.file_count(), 1);
    let (tree, source) = scan(&sub, Refresh);
    assert_eq!(source, Fresh);
    assert_eq!(tree.file_count(), 0);
    assert!(matches!(scan(&peer, Normal).1, Cached(_)));
    assert_eq!(scan(&deep, Normal).0.file_count(), 0);
    assert_eq!(scan(&root, Normal).1, Fresh);
    assert_eq!(clear_at(&dir).unwrap(), 3);
    assert_eq!(clear_at(&dir).unwrap(), 0);
    let db = Connection::open(dir.join("trees.sqlite3")).unwrap();
    let entries: i64 = db
        .query_row("SELECT count(*) FROM entries", [], |r| r.get(0))
        .unwrap();
    assert_eq!(entries, 0);
    assert!(peer.is_dir());
}
