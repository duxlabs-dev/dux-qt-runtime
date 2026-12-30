//! Removes what cargo built and no longer uses. It never does so itself, and each change of a dependency, a feature or
//! a profile leaves another copy of every crate that depends on it.

use std::collections::HashMap;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::tools::{Result, root};

/// Of the same crate built the same way, with other dependencies: for the workspace, with `native` and for one package.
const BUILDS: usize = 4;
/// Of a crate's name, which its library, its tests and clippy share.
const INCREMENTAL: usize = 8;
const LIMIT: u64 = 16_000_000_000;
const LOCKS: [&str; 3] = [".cargo-lock", ".cargo-artifact-lock", ".cargo-build-lock"];

pub fn sweep() -> Result {
    let mut freed = 0;
    let mut kept = Vec::new();
    let mut held = Vec::new();
    for profile in profiles(&root().join("target"), 3) {
        let Some(locks) = lock(&profile)? else {
            eprintln!("Skipping {}: cargo is at work there.", profile.display());
            continue;
        };
        held.push(locks);
        let units = split(units(&profile.join("build")), BUILDS);
        let incremental = split(incremental(&profile.join("incremental")), INCREMENTAL);
        for (stay, old) in [units, incremental] {
            kept.extend(stay.into_iter().map(|(used, folder)| (used, size(&folder), folder)));
            for (_, folder) in old {
                freed += remove(&folder)?;
            }
        }
    }
    for folder in beyond(kept, LIMIT) {
        freed += remove(&folder)?;
    }
    eprintln!("Swept {:.1} GB of old builds from target.", freed as f64 / 1e9);
    Ok(())
}

fn remove(folder: &Path) -> Result<u64> {
    let freed = size(folder);
    fs::remove_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    Ok(freed)
}

/// `target/debug`, `target/<triple>/debug`, `target/<directory of a check>/<triple>/debug`.
fn profiles(folder: &Path, depth: usize) -> Vec<PathBuf> {
    folders(folder)
        .into_iter()
        .flat_map(|folder| match depth {
            _ if folder.join(".cargo-build-lock").is_file() => vec![folder],
            0 => Vec::new(),
            _ => profiles(&folder, depth - 1),
        })
        .collect()
}

fn lock(profile: &Path) -> Result<Option<Vec<File>>> {
    let mut held = Vec::new();
    for path in LOCKS.map(|name| profile.join(name)).into_iter().filter(|path| path.is_file()) {
        let file = File::options().write(true).open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        match file.try_lock() {
            Ok(()) => held.push(file),
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(e)) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Ok(Some(held))
}

struct Unit {
    folder: PathBuf,
    /// What tells it from others, but for its dependencies. `None` for what stays.
    kind: Option<String>,
    fingerprint: u64,
    dependencies: Vec<u64>,
    used: SystemTime,
    executable: bool,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Priority {
    DebugLink(SystemTime),
    Other(SystemTime),
}

type Folders = Vec<(Priority, PathBuf)>;

fn units(build: &Path) -> HashMap<String, Folders> {
    let mut units: Vec<Unit> =
        folders(build).iter().flat_map(|package| folders(package)).filter_map(|folder| read_unit(&folder)).collect();
    use_with_users(&mut units);
    let mut alike: HashMap<String, Folders> = HashMap::new();
    let debug = build == root().join("target/debug/build");
    for unit in units {
        let Some(kind) = unit.kind else { continue };
        let priority =
            if debug && unit.executable { Priority::DebugLink(unit.used) } else { Priority::Other(unit.used) };
        alike.entry(kind).or_default().push((priority, unit.folder));
    }
    alike
}

/// Cargo leaves no trace when it takes a unit as it is, so one is as new as the newest that was built with it.
fn use_with_users(units: &mut [Unit]) {
    let places: HashMap<u64, usize> = units.iter().enumerate().map(|(i, unit)| (unit.fingerprint, i)).collect();
    let mut changed: Vec<usize> = (0..units.len()).collect();
    while let Some(user) = changed.pop() {
        let used = units[user].used;
        for i in 0..units[user].dependencies.len() {
            let Some(&dependency) = places.get(&units[user].dependencies[i]) else { continue };
            if units[dependency].used < used {
                units[dependency].used = used;
                changed.push(dependency);
            }
        }
    }
}

fn read_unit(folder: &Path) -> Option<Unit> {
    let files: Vec<PathBuf> =
        fs::read_dir(folder.join("fingerprint")).ok()?.flatten().map(|file| file.path()).collect();
    let json = files.iter().find(|file| file.extension().is_some_and(|e| e == "json"))?;
    let hash = fs::read_to_string(json.with_extension("")).ok()?;
    let used = files.iter().filter_map(|file| file.metadata().ok()?.modified().ok()).max()?;
    let name = json.file_name()?.to_string_lossy();
    let package = folder.parent()?.file_name()?.to_string_lossy();
    let json: serde_json::Value = serde_json::from_slice(&fs::read(json).ok()?).ok()?;
    let same = ["target", "profile", "path", "features", "compile_kind", "rustflags"].map(|key| json[key].to_string());
    // The runs of build scripts look the same for two versions of a package. They are small.
    let kind = (!name.starts_with("run-build-script")).then(|| format!("{package} {name} {}", same.join(" ")));
    let executable = (name.starts_with("test-") || name.starts_with("example-"))
        && fs::read_dir(folder.join("out")).into_iter().flatten().flatten().any(|entry| {
            let path = entry.path();
            path.extension().is_none_or(|ext| ext == "exe") && path.is_file()
        });
    Some(Unit {
        folder: folder.to_owned(),
        kind,
        // Cargo writes the bytes as they lie in memory.
        fingerprint: u64::from_str_radix(hash.trim(), 16).ok()?.swap_bytes(),
        dependencies: json["deps"].as_array()?.iter().filter_map(|dependency| dependency[3].as_u64()).collect(),
        used,
        executable,
    })
}

fn incremental(incremental: &Path) -> HashMap<String, Folders> {
    let mut alike: HashMap<String, Folders> = HashMap::new();
    for folder in folders(incremental) {
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let Some((name, _)) = name.rsplit_once('-') else { continue };
        let Ok(used) = folder.metadata().and_then(|m| m.modified()) else { continue };
        alike.entry(name.to_owned()).or_default().push((Priority::Other(used), folder));
    }
    alike
}

/// The newest of each kind, and the others.
fn split(alike: HashMap<String, Folders>, kept: usize) -> (Folders, Folders) {
    let (mut stay, mut old) = (Vec::new(), Vec::new());
    for mut folders in alike.into_values() {
        folders.sort_by(|a, b| b.cmp(a));
        old.extend(folders.split_off(kept.min(folders.len())));
        stay.append(&mut folders);
    }
    (stay, old)
}

fn beyond(mut folders: Vec<(Priority, u64, PathBuf)>, limit: u64) -> impl Iterator<Item = PathBuf> {
    folders.sort_by(|a, b| b.cmp(a));
    let mut total = 0;
    folders.into_iter().filter_map(move |(_, size, folder)| {
        total += size;
        (total > limit).then_some(folder)
    })
}

fn folders(path: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(path).into_iter().flatten().flatten();
    entries.filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir())).map(|entry| entry.path()).collect()
}

fn size(path: &Path) -> u64 {
    let entries = fs::read_dir(path).into_iter().flatten().flatten();
    entries
        .map(|entry| match entry.metadata() {
            Ok(metadata) if metadata.is_dir() => size(&entry.path()),
            Ok(metadata) => metadata.len(),
            Err(_) => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dependency_is_as_new_as_its_users() {
        let at = |seconds| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        let unit = |fingerprint, dependencies: &[u64], used| Unit {
            folder: PathBuf::new(),
            kind: None,
            fingerprint,
            dependencies: dependencies.to_vec(),
            used: at(used),
            executable: false,
        };
        let mut units = [unit(1, &[], 1), unit(2, &[1], 2), unit(3, &[2, 7], 9), unit(4, &[], 4)];
        use_with_users(&mut units);
        assert_eq!(units.map(|unit| unit.used), [9, 9, 9, 4].map(at));
    }

    #[test]
    fn the_newest_stay() {
        let at = |seconds| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        let folders = [3, 1, 4, 2].map(|n| (Priority::Other(at(n)), PathBuf::from(n.to_string())));
        let (stay, old) = split(HashMap::from([(String::new(), folders.into())]), 2);
        assert_eq!(stay, [4, 3].map(|n| (Priority::Other(at(n)), PathBuf::from(n.to_string()))));
        assert_eq!(old, [2, 1].map(|n| (Priority::Other(at(n)), PathBuf::from(n.to_string()))));
    }

    #[test]
    fn relink_debug_tests_before_rebuilding_release() {
        let old = SystemTime::UNIX_EPOCH;
        let recent = old + std::time::Duration::from_secs(1);
        let folders = vec![
            (Priority::DebugLink(recent), 10, PathBuf::from("test")),
            (Priority::Other(old), 10, PathBuf::from("release")),
        ];
        assert_eq!(beyond(folders, 10).collect::<Vec<_>>(), [PathBuf::from("test")]);
    }

    #[test]
    fn the_oldest_go_beyond_the_limit() {
        let at = |seconds| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        let folders = [3, 1, 4, 2].map(|n| (Priority::Other(at(n)), 10, PathBuf::from(n.to_string())));
        assert_eq!(beyond(folders.into(), 25).collect::<Vec<_>>(), [PathBuf::from("2"), PathBuf::from("1")]);
    }
}
