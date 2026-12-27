//! LTO runs in rustc. Check the machine before starting and sample the compiler,
//! since the system linker alone accounts for little of the peak.
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::tools::Result;

pub fn available() -> Result<u64> {
    let mut mib =
        crate::tools::free_memory().ok_or("Cannot determine available memory for the distribution build.")? >> 20;
    // A container's limit can be much smaller than the host's available memory.
    if let Ok(groups) = fs::read_to_string("/proc/self/cgroup")
        && let Some(group) = groups.lines().find_map(|l| l.strip_prefix("0::/"))
        && !group.contains("..")
    {
        let root = Path::new("/sys/fs/cgroup");
        for dir in root.join(group).ancestors().take_while(|p| p.starts_with(root)) {
            let bytes = |name| fs::read_to_string(dir.join(name)).ok()?.trim().parse::<u64>().ok();
            if let (Some(limit), Some(used)) = (bytes("memory.max"), bytes("memory.current")) {
                mib = mib.min(limit.saturating_sub(used) >> 20);
            }
        }
    }
    Ok(mib)
}

// A compiler may start a linker via a driver. Include both, even when
// ps lists grandchildren first. Ignore other builds on this host.
fn usage(report: &str, cargo: u32) -> (u64, u64) {
    let processes: Vec<(u32, u32, u64)> = report
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
        })
        .collect();
    let mut pending = vec![cargo];
    let (mut peak, mut total) = (0, 0);
    while let Some(parent) = pending.pop() {
        for &(pid, ppid, rss) in &processes {
            if ppid == parent && pid != ppid {
                pending.push(pid);
                peak = peak.max(rss);
                total += rss;
            }
        }
    }
    (peak, total)
}

pub fn build(command: &mut Command, need: u64) -> Result {
    let free = available()?;
    if free < need * 1024 {
        return Err(format!(
            "This build needs {need} GiB available, found {free} MiB. Free memory or build on a larger machine."
        ));
    }
    let mut cargo = command.spawn().map_err(|e| format!("cargo: {e}"))?;
    let mut peak = 0;
    let mut combined = 0;
    let status = loop {
        if let Some(status) = cargo.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if let Ok(ps) = Command::new("ps").args(["-A", "-o", "pid=,ppid=,rss="]).output() {
            let (largest, total) = usage(&String::from_utf8_lossy(&ps.stdout), cargo.id());
            peak = peak.max(largest);
            combined = combined.max(total);
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    if peak == 0 {
        eprintln!("No compiler observed (cached build or compiler wrapper).");
    } else {
        eprintln!(
            "Peak compiler or linker RSS (sampled) {} MiB, simultaneous build processes {} MiB",
            peak / 1024,
            combined / 1024
        );
    }
    if status.success() { Ok(()) } else { Err(format!("cargo build failed ({status})")) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts_the_link_and_its_driver_once() {
        let ps = "19 12 300\n7 2 50\n12 7 30\n11 2 70\n5 1 800\n2 1 20";
        assert_eq!(super::usage(ps, 2), (300, 450));
    }
}
