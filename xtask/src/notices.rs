//! Cargo's selected runtime graph, including local forks. Keep paths out of the result.
use crate::tools::{Result, cargo, output, root};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn query(args: &[&str]) -> Result<String> {
    output(&mut cargo(args.iter().copied())?)
}

fn files(dir: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut paths = BTreeSet::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        if ["licen", "copying", "copyright", "notice", "unlicense", "third_party", "third-party"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        {
            if path.is_file() {
                paths.insert(path);
            } else if path.is_dir() {
                for file in fs::read_dir(&path).map_err(|e| e.to_string())? {
                    let file = file.map_err(|e| e.to_string())?.path();
                    if file.is_file() {
                        paths.insert(file);
                    }
                }
            }
        }
    }
    Ok(paths)
}

fn texts(package: &Value) -> Result<BTreeSet<PathBuf>> {
    let name = package["name"].as_str().ok_or("missing name")?;
    let dir =
        Path::new(package["manifest_path"].as_str().ok_or("missing manifest")?).parent().ok_or("missing directory")?;
    let mut paths = files(dir)?;
    let extra = root().join("xtask/licenses");
    if let Some(path) = package["license_file"].as_str() {
        paths.insert(dir.join(path));
    }
    if name.starts_with("rune-") || name == "procwatch" {
        paths.insert(extra.join("Rune-MIT"));
    }
    if name == "rune-text-fonts" {
        for font in ["Inter", "IBMPlexMono"] {
            paths.insert(dir.join(format!("assets/{font}-LICENSE.txt")));
        }
    }
    if paths.is_empty() {
        match name {
            "alloc-stdlib" => {
                paths.insert(extra.join("alloc-stdlib-BSD"));
            }
            name if name.starts_with("oxc_") => {
                paths.insert(extra.join("Oxc-MIT"));
            }
            name if name.starts_with("objc2") || name == "block2" => {
                paths.extend([extra.join("objc2-MIT"), extra.join("objc2.md")]);
            }
            "debug-fn" | "isnt" | "kbvm" | "kbvm-proc" | "linearize" | "linearize-derive" | "secure-execution"
            | "spirv"
                if package["license"].as_str().is_some_and(|s| s.contains("Apache-2.0")) =>
            {
                paths.insert(extra.join("Apache-2.0"));
            }
            _ => return Err(format!("Missing licence text for {name}")),
        }
    }
    Ok(paths)
}

/// The licences inside the protocol files that our bindings are made of.
fn protocols() -> Result<Vec<(String, String)>> {
    let folder = root().join("crates/dux-rune/protocols");
    let mut found = Vec::new();
    for entry in fs::read_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let copyright = text.split_once("<copyright>").and_then(|(_, rest)| rest.split_once("</copyright>"));
        let (copyright, _) = copyright.ok_or(format!("{name} names no licence"))?;
        let lines: Vec<_> = copyright.trim().lines().map(str::trim).collect();
        found.push((name, lines.join("\n") + "\n"));
    }
    Ok(found)
}

fn collect(target: &str) -> Result<String> {
    // Metadata alone unifies optional dependencies with other workspace members.
    let mut args = vec![
        "tree",
        "--locked",
        "--offline",
        "--target",
        target,
        "-p",
        "dux-qt-runtime",
        "--edges",
        "normal",
        "--prefix",
        "none",
        "--format",
        "{p}",
    ];
    if target.ends_with("apple-darwin") {
        args.extend(["-p", "dux-mac-app"]);
    }
    let tree = query(&args)?;
    let mut wanted: BTreeSet<_> = tree
        .lines()
        .filter(|s| !s.is_empty())
        .map(|line| line.split_whitespace().take(2).collect::<Vec<_>>().join(" "))
        .collect();
    let data = query(&["metadata", "--locked", "--offline", "--format-version", "1", "--filter-platform", target])?;
    let meta: Value = serde_json::from_str(&data).map_err(|e| e.to_string())?;
    let mut groups = BTreeMap::<String, BTreeSet<String>>::new();
    if target.contains("linux") {
        for (name, text) in protocols()? {
            groups.entry(text).or_default().insert(format!("Wayland protocol {name}"));
        }
    }
    let mut add = |label: String, path: &Path| -> Result {
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if text.trim().is_empty() {
            return Err(format!("Empty notice for {label}"));
        }
        groups.entry(text).or_default().insert(label);
        Ok(())
    };
    add("Rust standard library (Rust contributors)".into(), &root().join("xtask/licenses/Apache-2.0"))?;
    add("Unicode data".into(), &root().join("crates/dux-quick/tools/icu/LICENSE-Unicode"))?;
    for p in meta["packages"].as_array().ok_or("missing packages")? {
        let name = p["name"].as_str().ok_or("missing name")?;
        let key = format!("{name} v{}", p["version"].as_str().ok_or("missing version")?);
        if !wanted.remove(&key) || name.starts_with("dux-") {
            continue;
        }
        for file in texts(p)? {
            add(
                format!(
                    "{key} ({}) {}",
                    p["license"].as_str().unwrap_or("see file"),
                    file.file_name().unwrap_or_default().to_string_lossy()
                ),
                &file,
            )?;
        }
    }
    if !wanted.is_empty() {
        return Err(format!("Missing Cargo metadata for {wanted:?}"));
    }
    let mut out = format!("Runtime dependencies for {target} (normal Cargo edges, including macros)\n");
    for (text, labels) in groups {
        out.push_str("\n----------------------------------------\n");
        for label in labels {
            out.push_str(&label);
            out.push('\n');
        }
        out.push('\n');
        out.push_str(&text);
        out.push('\n');
    }
    Ok(out)
}

pub fn write(dir: &Path) -> Result {
    let result = collect(&crate::tools::host()?)?;
    let rust =
        PathBuf::from(crate::tools::rustc(&["--print", "sysroot"])?).join("share/doc/rust/COPYRIGHT-library.html");
    if rust.is_file() {
        replace(dir, "COPYRIGHT-library.html", &fs::read(&rust).map_err(|e| e.to_string())?)?;
    } else {
        eprintln!("No detailed Rust standard library notices at {}. See the toolchain distribution.", rust.display());
    }
    replace(dir, "THIRD_PARTY_NOTICES.txt", result.as_bytes())
}

fn replace(dir: &Path, name: &str, bytes: &[u8]) -> Result {
    let tmp = dir.join(format!("notices-{}.tmp", std::process::id()));
    let output = dir.join(name);
    fs::create_dir_all(dir)
        .and_then(|_| fs::File::create_new(&tmp))
        .map_err(|e| format!("{}: {e}", tmp.display()))?
        .write_all(bytes)
        .and_then(|_| fs::rename(&tmp, &output))
        .map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("{}: {e}", output.display())
        })
}

#[test]
#[ignore = "requires cargo fetch for every distribution platform"]
fn distributions() {
    for target in ["aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu", "aarch64-apple-darwin"] {
        let text = collect(target).unwrap();
        assert_eq!(text, collect(target).unwrap());
        assert_eq!(text.contains("objc2 v"), target.ends_with("darwin"));
    }
}
