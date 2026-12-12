use super::{DirEntry, Result};
use anyhow::{anyhow, ensure, Context};
use std::collections::HashMap;
use std::fs;
use std::time::Instant;

const WINDOW: u64 = super::WINDOW.as_millis() as u64;
const MAX_GAP: u64 = 2_500;
const INTERVAL_MS: u64 = 1_000;

struct Process {
    pid: u32,
    parent: u32,
    start: u64,
    bytes: u64,
    swap: Option<u64>,
    name: String,
}

struct Sample {
    time: u64,
    processes: Vec<Process>,
}

fn parse_stat(pid: u32, stat: &str, page_size: u64) -> Option<Process> {
    // The command name may contain spaces and right parentheses.
    let (_, rest) = stat.split_once('(')?;
    let (name, fields) = rest.rsplit_once(')')?;
    let mut fields = fields.split_whitespace();
    let parent = fields.nth(1)?.parse().ok()?;
    let start = fields.nth(17)?.parse().ok()?; // Field 22, start time in ticks.
    let pages: u64 = fields.nth(1)?.parse().ok()?; // Field 24, resident pages.
    let name = name
        .chars()
        .map(|ch| {
            if ch.is_control() || ch == '/' {
                '�'
            } else {
                ch
            }
        })
        .collect();
    Some(Process {
        pid,
        parent,
        start,
        swap: None,
        bytes: pages.checked_mul(page_size)?,
        name,
    })
}

fn capture(time: u64, page_size: u64) -> Result<Sample> {
    let mut processes = Vec::new();
    for entry in fs::read_dir("/proc")?.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            continue;
        };
        // Processes can exit or become inaccessible while /proc is being enumerated.
        if let Ok(stat) = fs::read(entry.path().join("stat")) {
            if let Some(mut process) = parse_stat(pid, &String::from_utf8_lossy(&stat), page_size) {
                process.swap = fs::read(entry.path().join("status"))
                    .ok()
                    .and_then(|status| {
                        let text = String::from_utf8_lossy(&status);
                        let field = text.lines().find_map(|line| line.strip_prefix("VmSwap:"))?;
                        field
                            .trim()
                            .strip_suffix(" kB")?
                            .trim()
                            .parse::<u64>()
                            .ok()?
                            .checked_mul(1024)
                    });
                processes.push(process);
            }
        }
    }
    Ok(Sample { time, processes })
}

pub fn sample(window: std::time::Duration) -> Result<DirEntry> {
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    ensure!(page_size > 0, "Could not determine the system page size");

    let started = Instant::now();
    let mut samples = vec![capture(0, page_size as u64)?];
    let mut offset = std::time::Duration::from_millis(INTERVAL_MS);
    while offset < window {
        std::thread::sleep(offset.saturating_sub(started.elapsed()));
        let elapsed = started.elapsed();
        if elapsed >= window {
            break;
        }
        samples.push(capture(elapsed.as_millis() as u64, page_size as u64)?);
        // Skip a missed interval instead of taking back-to-back samples.
        let next_ms = (started.elapsed().as_millis() as u64 / INTERVAL_MS + 1) * INTERVAL_MS;
        offset = std::time::Duration::from_millis(next_ms);
    }
    std::thread::sleep(window.saturating_sub(started.elapsed()));
    average(&samples, window.as_millis() as u64)
}

fn average(samples: &[Sample], end_time: u64) -> Result<DirEntry> {
    let start = end_time
        .checked_sub(WINDOW)
        .context("Memory sample window is shorter than 10 seconds")?;
    let end_index = samples.partition_point(|sample| sample.time <= end_time);
    let samples = &samples[..end_index];
    let first = samples
        .partition_point(|sample| sample.time <= start)
        .checked_sub(1)
        .ok_or_else(|| anyhow!("Memory samples do not cover the full measurement window"))?;
    let mut totals = HashMap::new();
    for (index, sample) in samples.iter().enumerate().skip(first) {
        let end = samples.get(index + 1).map_or(end_time, |next| next.time);
        ensure!(
            end - sample.time <= MAX_GAP,
            "Memory samples have a gap in the measurement window"
        );
        let duration = end - sample.time.max(start);
        if duration == 0 {
            continue;
        }
        let parents: HashMap<_, _> = sample.processes.iter().map(|p| (p.pid, p)).collect();
        for process in &sample.processes {
            // An absent PID contributes zero. Start time prevents reuse of a PID from merging processes.
            let total = totals
                .entry((process.pid, process.start))
                .or_insert_with(|| {
                    let parent = parents
                        .get(&process.parent)
                        .filter(|p| p.pid != process.pid && p.start <= process.start)
                        .filter(|p| {
                            p.pid != 1
                                && !matches!(
                                    p.name.as_str(),
                                    "systemd"
                                        | "init"
                                        | "launchd"
                                        | "gnome-session-b"
                                        | "xfce4-session"
                                        | "ksmserver"
                                )
                        })
                        .map(|p| (p.pid, p.start));
                    (0_u128, "", parent, Some(0_u128))
                });
            total.0 += u128::from(process.bytes) * u128::from(duration);
            total.1 = &process.name;
            total.3 = total
                .3
                .zip(process.swap)
                .map(|(sum, bytes)| sum + u128::from(bytes) * u128::from(duration));
        }
    }

    let mut root = DirEntry::new("processes".into(), true);
    // Assemble leaves first. A process is attached to its first observed parent.
    let mut nodes = std::collections::BTreeMap::new();
    let mut child_counts = HashMap::new();
    for (key, (sum, name, parent, swap)) in totals {
        let (pid, start) = key;
        let path = root
            .path
            .join(start.to_string())
            .join(format!("{name} [{pid}]"));
        let bytes = (sum / u128::from(WINDOW)) as u64;
        let memory = declutter::models::dir_entry::ProcessMemory {
            pid,
            name: name.to_owned(),
            rss: bytes,
            swap: swap.map(|sum| (sum / u128::from(WINDOW)) as u64),
        };
        nodes.insert(key, (DirEntry::new(path, true), memory, parent));
        if let Some(parent) = parent {
            *child_counts.entry(parent).or_insert(0usize) += 1;
        }
    }
    let mut ready: Vec<_> = nodes
        .keys()
        .filter(|key| !child_counts.contains_key(*key))
        .copied()
        .collect();
    while let Some(key) = ready.pop() {
        let (mut entry, memory, parent) = nodes.remove(&key).unwrap();
        let bytes = memory.rss;
        let has_swap = memory.swap.unwrap_or(0) > 0;
        if entry.children.as_ref().is_some_and(Vec::is_empty) {
            entry = DirEntry::new(entry.path, false).with_size(bytes, false);
        } else {
            let label = format!("{} (self)", entry.name());
            let mut own = DirEntry::new(entry.path.join(label), false).with_size(bytes, false);
            own.process = Some(Box::new(memory.clone()));
            entry.add_child(own);
            entry.finalize();
        }
        entry.process = Some(Box::new(memory));
        let visible = entry.is_dir || bytes > 0 || has_swap;
        if let Some(parent) = parent {
            if visible {
                nodes.get_mut(&parent).unwrap().0.add_child(entry);
            }
            let remaining = child_counts.get_mut(&parent).unwrap();
            *remaining -= 1;
            if *remaining == 0 {
                ready.push(parent);
            }
        } else if visible {
            root.add_child(entry);
        }
    }
    ensure!(
        nodes.is_empty(),
        "Inconsistent process parent relationships"
    );
    root.finalize();
    Ok(root)
}

#[cfg(test)]
#[path = "../../tests/unit/process_memory.rs"]
mod tests;
