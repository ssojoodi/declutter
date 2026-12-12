use super::*;

fn process(start: u64, bytes: u64) -> Process {
    Process {
        pid: 42,
        parent: 0,
        start,
        bytes,
        swap: Some(bytes / 2),
        name: "worker".into(),
    }
}

#[test]
fn weights_only_the_measurement_window_and_distinguishes_reused_pids() {
    let samples: Vec<_> = (0..=12)
        .map(|second| Sample {
            time: second * 1_000,
            processes: match second {
                0..=4 => vec![process(1, 1_000)],
                5..=10 => vec![process(2, 2_000)],
                _ => vec![process(2, 1_000_000)],
            },
        })
        .collect();
    let root = average(&samples, 10_500).unwrap();
    let entries = root.children.unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].total_size, 1_100);
    assert_eq!(entries[1].total_size, 450);
    assert_ne!(entries[0].path, entries[1].path);
}

#[test]
fn rejects_partial_or_interrupted_samples() {
    let sample = |time| Sample {
        time,
        processes: vec![],
    };
    assert!(average(&[sample(1), sample(10_000)], 10_000).is_err());
    assert!(average(&[sample(0), sample(10_000)], 10_000).is_err());
}

#[test]
fn parses_resident_pages_and_start_time_with_a_complex_command_name() {
    let stat = format!("42 (test ) command) R {}123 456 7 999", "0 ".repeat(18));
    let parsed = parse_stat(42, &stat, 4096).unwrap();
    assert_eq!(parsed.name, "test ) command");
    assert_eq!(parsed.start, 123);
    assert_eq!(parsed.bytes, 7 * 4096);
}

#[test]
fn init_exposes_children_and_family_accounts_for_its_own_rss() {
    let samples = (0..10)
        .map(|i| Sample {
            time: i * 1000,
            processes: vec![
                Process {
                    pid: 1,
                    ..process(1, 10)
                },
                Process {
                    pid: 2,
                    parent: 1,
                    ..process(2, 20)
                },
                Process {
                    pid: 3,
                    parent: 2,
                    ..process(3, 30)
                },
            ],
        })
        .collect::<Vec<_>>();
    let tree = average(&samples, 10_000).unwrap();
    let roots = tree.children.unwrap();
    assert_eq!(roots.len(), 2);
    let family = &roots[0];
    assert_eq!(family.total_size, 50);
    assert_eq!(family.process.as_ref().unwrap().swap, Some(10));
    let children = family.children.as_ref().unwrap();
    assert_eq!(children[0].total_size, 30);
    assert_eq!(children[1].name(), "worker [2] (self)");
}
