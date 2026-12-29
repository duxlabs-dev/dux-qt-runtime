// SPDX-License-Identifier: LGPL-3.0-only
//! Pair the report TSVs. Time and input denominators are from the live run.
use std::{collections::BTreeMap, env, fs, path::Path};
type Row = BTreeMap<String, f64>;
fn row(base: &Path, file: &str, step: &str) -> Row {
    let text = fs::read_to_string(base.join(format!("{file}.stats"))).unwrap_or_else(|e| panic!("{file}: {e}"));
    let mut counts = Row::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        if parts.next() != Some(step) {
            continue;
        }
        counts.insert(parts.next().unwrap().into(), parts.next().unwrap().parse().unwrap());
    }
    assert!(counts.contains_key("ms"), "{file} {step}");
    assert!(!counts.contains_key("unknown.size"), "{file} {step}");
    counts
}
fn rate(r: &Row, key: &str, d: f64) -> f64 {
    r.get(key).copied().unwrap_or_default() / d
}
fn main() {
    let dir = env::args().nth(1).unwrap();
    let base = Path::new(&dir);
    println!(
        "| Two-minute sample, per minute | Syscalls | Voluntary switches | Requests | D-Bus | File reads | Inotify reads | Inotify control | Frames |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|---:|---:|");
    for (file, steps) in [
        ("minutes", "bar two locked powered-off disabled"),
        ("bareclock", "minutes video"),
        ("secondclock", "seconds two-seconds"),
        ("traffic", "traffic"),
        ("music", "music"),
        ("visual", "visual"),
        ("files", "unfocused covered minimised"),
        ("calendar", "unfocused covered minimised"),
    ] {
        for step in steps.split_whitespace() {
            let pair = ["Q", "R"].map(|p| {
                let live = row(base, &format!("{p}{file}"), step);
                let trace = row(base, &format!("{p}T{file}"), step);
                assert!(row(base, &format!("{p}T{file}"), "start")["syscalls"] > 0.);
                for r in [&live, &trace] {
                    assert!((120000.0..121000.0).contains(&r["ms"]));
                }
                [
                    (&trace, "syscalls"),
                    (&live, "voluntary"),
                    (&live, "requests"),
                    (&live, "messages"),
                    (&trace, "file.read"),
                    (&trace, "inotify.read"),
                    (&trace, "inotify.control"),
                    (&live, "frames"),
                ]
                .map(|(r, k)| rate(r, k, r["ms"] / 60000.))
            });
            let app = if matches!(file, "calendar" | "files") { file } else { "shell" };
            print!("| {app} {step} |");
            for i in 0..pair[0].len() {
                print!(" {:.1} / {:.1} |", pair[0][i], pair[1][i]);
            }
            println!();
        }
    }
    println!(
        "\n| Stream | Inputs | Requests | Commits | Bare | Buffers made | Damaged pixels | Full damages | Frames |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|---:|---:|");
    for (app, step, event) in [
        ("shell", "bar", "wl_pointer.motion"),
        ("shell", "dock", "wl_pointer.motion"),
        ("shell", "slider", "wl_pointer.motion"),
        ("shell", "type", "wl_keyboard.key"),
        ("files", "list", "wl_pointer.motion"),
        ("files", "resize", "xdg_toplevel.configure"),
    ] {
        let pair = ["qt", "ours"].map(|side| {
            let mut total = Row::new();
            for i in 1..=3 {
                let r = row(base, &format!("{app}-{side}-{}Stream{i}", &side[..1]), step);
                for (k, v) in r {
                    *total.entry(k).or_default() += v;
                }
            }
            let received = total[&format!("event.{event}")];
            // Sway may coalesce resize commands or echo a configure after a commit.
            let n = match step {
                "resize" => 3. * 60.,
                "type" => received / 2.,
                _ => received,
            };
            assert!(n > 0.);
            let mut out = vec![n];
            out.extend(
                ["requests", "wl.wl_surface.commit", "bare", "new.wl_buffer", "damage", "damage.full", "frames"]
                    .map(|k| rate(&total, k, n)),
            );
            out
        });
        print!("| {app} {step} |");
        for i in 0..pair[0].len() {
            let digits = if matches!(i, 0 | 5) { 0 } else { 2 };
            print!(" {:.*} / {:.*} |", digits, pair[0][i], digits, pair[1][i]);
        }
        println!();
    }
}
