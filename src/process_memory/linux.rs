use super::{DirEntry, Result};
use anyhow::{anyhow, ensure, Context};
use std::collections::HashMap;
use std::fs;
use std::time::Instant;

const MAX_GAP: u64 = 2_500;
const INTERVAL_MS: u64 = 500;

fn next_sample(elapsed: std::time::Duration) -> std::time::Duration {
    let interval = elapsed.as_millis() as u64 / INTERVAL_MS + 1;
    std::time::Duration::from_millis(interval * INTERVAL_MS)
}

struct Process {
    pid: u32,
    parent: u32,
    start: u64,
    ticks: u64,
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
    let user: u64 = fields.nth(9)?.parse().ok()?;
    let ticks = user.checked_add(fields.next()?.parse().ok()?)?;
    let start = fields.nth(6)?.parse().ok()?; // Field 22, start time in ticks.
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
        ticks,
        swap: None,
        bytes: pages.checked_mul(page_size)?,
        name,
    })
}

fn capture(time: u64, page_size: u64, power: bool) -> Result<Sample> {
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
                if !power {
                    process.swap = fs::read(entry.path().join("status"))
                        .ok()
                        .and_then(|status| {
                            let text = String::from_utf8_lossy(&status);
                            let field =
                                text.lines().find_map(|line| line.strip_prefix("VmSwap:"))?;
                            field
                                .trim()
                                .strip_suffix(" kB")?
                                .trim()
                                .parse::<u64>()
                                .ok()?
                                .checked_mul(1024)
                        });
                }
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
    let mut samples = vec![capture(0, page_size as u64, false)?];
    let mut offset = std::time::Duration::from_millis(INTERVAL_MS);
    while offset < window {
        std::thread::sleep(offset.saturating_sub(started.elapsed()));
        let elapsed = started.elapsed();
        if elapsed >= window {
            break;
        }
        samples.push(capture(
            elapsed.as_millis() as u64,
            page_size as u64,
            false,
        )?);
        // Skip a missed interval instead of taking back-to-back samples.
        offset = next_sample(started.elapsed());
    }
    std::thread::sleep(window.saturating_sub(started.elapsed()));
    average(
        &samples,
        window.as_millis() as u64,
        window.as_millis() as u64,
    )
}

fn average(samples: &[Sample], end_time: u64, window_ms: u64) -> Result<DirEntry> {
    let start = end_time
        .checked_sub(window_ms)
        .context("Memory sample window is shorter than requested")?;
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
                    let parent = parent_of(process, &parents);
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

    let entries = totals.into_iter().map(|(key, (sum, name, parent, swap))| {
        let rss = (sum / u128::from(window_ms)) as u64;
        (
            key,
            parent,
            ProcessMemory {
                pid: key.0,
                name: name.to_owned(),
                rss,
                swap: swap.map(|sum| (sum / u128::from(window_ms)) as u64),
                power: None,
            },
            rss,
        )
    });
    build_tree(entries)
}

use declutter::models::dir_entry::ProcessMemory;
type Identity = (u32, u64);

fn build_tree(
    entries: impl Iterator<Item = (Identity, Option<Identity>, ProcessMemory, u64)>,
) -> Result<DirEntry> {
    let mut root = DirEntry::new("processes".into(), true);
    // Assemble leaves first. A process is attached to its first observed parent.
    let mut nodes = std::collections::BTreeMap::new();
    let mut child_counts = HashMap::new();
    for (key, parent, memory, weight) in entries {
        let path = root
            .path
            .join(key.1.to_string())
            .join(format!("{} [{}]", memory.name, key.0));
        nodes.insert(key, (DirEntry::new(path, true), memory, weight, parent));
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
        let (mut entry, memory, bytes, parent) = nodes.remove(&key).unwrap();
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

fn parent_of(process: &Process, parents: &HashMap<u32, &Process>) -> Option<Identity> {
    parents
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
        .map(|p| (p.pid, p.start))
}

struct Package {
    counter: std::path::PathBuf,
    range: u64,
    previous: u64,
}

fn counter(path: &std::path::Path) -> Result<u64> {
    Ok(fs::read_to_string(path)?.trim().parse()?)
}

fn packages() -> Result<Vec<Package>> {
    let mut meters = Vec::new();
    for entry in fs::read_dir("/sys/class/powercap")? {
        let path = entry?.path();
        if !fs::read_to_string(path.join("name"))
            .unwrap_or_default()
            .trim()
            .starts_with("package-")
        {
            continue;
        }
        let energy = path.join("energy_uj");
        meters.push(Package {
            previous: counter(&energy)?,
            range: counter(&path.join("max_energy_range_uj"))?,
            counter: energy,
        });
    }
    Ok(meters)
}

impl Package {
    fn delta(&mut self) -> Result<u64> {
        let next = counter(&self.counter)?;
        let delta = if next >= self.previous {
            next - self.previous
        } else {
            self.range
                .checked_sub(self.previous)
                .context("Invalid package energy counter")?
                + next
        };
        self.previous = next;
        Ok(delta)
    }
}

pub fn power(window: std::time::Duration) -> Result<(DirEntry, bool)> {
    let sampler = std::process::id();
    let mut meters = packages().unwrap_or_default();
    let mut measured = !meters.is_empty();
    let start = Instant::now();
    let mut previous = HashMap::new();
    let mut totals = HashMap::new();
    let mut deadline = std::time::Duration::ZERO;
    loop {
        std::thread::sleep(deadline.saturating_sub(start.elapsed()));
        let sample = capture(0, 1, true)?;
        let elapsed = start.elapsed();
        let energy = meters
            .iter_mut()
            .try_fold(0u64, |sum, m| Ok::<_, anyhow::Error>(sum + m.delta()?));
        if energy.is_err() {
            measured = false;
            meters.clear();
        }
        let parents = sample
            .processes
            .iter()
            .filter(|p| p.pid != sampler)
            .map(|p| (p.pid, p))
            .collect();
        let mut next = HashMap::new();
        let mut active = Vec::new();
        let mut interval_ticks = 0;
        for p in &sample.processes {
            let key = (p.pid, p.start);
            if p.pid != sampler {
                totals
                    .entry(key)
                    .or_insert_with(|| (p.name.clone(), parent_of(p, &parents), 0u64, 0f64));
            }
            if let Some(old) = previous.get(&key) {
                let delta = p.ticks.saturating_sub(*old);
                if delta > 0 {
                    // Leave the sampler's portion of package energy unattributed.
                    if p.pid != sampler {
                        active.push((key, delta));
                    }
                    interval_ticks += delta;
                }
            }
            next.insert(key, p.ticks);
        }
        let energy = energy.unwrap_or_default() as f64;
        for (key, delta) in active {
            let total = totals.get_mut(&key).unwrap();
            total.2 += delta;
            total.3 += energy * delta as f64 / interval_ticks as f64;
        }
        previous = next;
        if elapsed >= window {
            let ticks = totals.values().map(|t| t.2).sum::<u64>();
            let entries = totals
                .into_iter()
                .map(|(key, (name, parent, active, energy))| {
                    // Store microwatts, or hundredths of one percent of observed CPU time.
                    let value = if measured {
                        (energy / elapsed.as_secs_f64()).round() as u64
                    } else {
                        (active * 10_000 + ticks / 2) / ticks.max(1)
                    };
                    (
                        key,
                        parent,
                        ProcessMemory {
                            pid: key.0,
                            name,
                            rss: 0,
                            swap: None,
                            power: Some(value),
                        },
                        value,
                    )
                });
            return Ok((build_tree(entries)?, measured));
        }
        deadline = window.min(next_sample(start.elapsed()));
    }
}
