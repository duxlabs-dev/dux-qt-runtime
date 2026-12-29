// SPDX-License-Identifier: LGPL-3.0-only
//! Pair three syscall traces with three independent scheduler samples.
use super::{Counts, range, read};
use std::path::Path;

fn above(q: &[f64], ours: &[f64]) -> bool {
    q.len() == 3 && ours.len() == 3 && ours.iter().all(|o| q.iter().all(|v| o > v))
}

fn metric(c: &Counts, key: &str) -> Option<f64> {
    let n = |k: &str| c.get(k).copied().unwrap_or_default() as f64;
    match key {
        "requests/frame" => (n("frames") > 0.).then(|| n("requests") / n("frames")),
        "voluntary" => c.get(key).map(|v| *v as f64),
        _ => Some(n(key)),
    }
}

pub fn table(base: &Path) {
    let mut over = String::new();
    let mut all = String::new();
    let cols =
        ["requests", "frames", "bare", "new.wl_buffer", "requests/frame", "syscalls", "messages", "calls", "voluntary"];
    for (app, plan) in
        [("shell", "shell"), ("shell", "idle"), ("calendar", "calendar"), ("files", "files"), ("files", "fling")]
    {
        let data = ["qt", "ours"].map(|side| {
            (1..=3)
                .map(|i| {
                    let load = |mode: &str| {
                        let dir = base.join(format!("{app}-{side}-{plan}{mode}{i}"));
                        assert_eq!(dir.join("trace").exists(), mode == "Trace", "{}", dir.display());
                        let rows = read(&dir);
                        assert!(rows.iter().any(|(op, c)| op == "start"
                            && c.contains_key(if mode == "Trace" { "syscalls" } else { "voluntary" })));
                        rows
                    };
                    let traced = load("Trace");
                    let mut live = load("Live");
                    assert_eq!(traced.len(), live.len());
                    for ((name, counts), (step, row)) in traced.iter().zip(&mut live) {
                        assert_eq!(name, step);
                        assert_eq!(
                            row.get("frames").copied().unwrap_or(0) + row.get("bare").copied().unwrap_or(0),
                            row.get("wl.wl_surface.commit").copied().unwrap_or(0)
                        );
                        if step == "context-open" {
                            for sample in [counts, &*row] {
                                assert!(
                                    sample.contains_key("editor.releaseToAttachUs"),
                                    "invalid click in {side} {plan} {i}"
                                );
                            }
                        }
                        row.insert("syscalls".into(), counts.get("syscalls").copied().unwrap_or(0));
                        if step == "first" {
                            for k in ["messages", "calls"] {
                                row.insert(k.into(), counts.get(k).copied().unwrap_or(0));
                            }
                        }
                    }
                    live
                })
                .collect::<Vec<_>>()
        });
        let expected = &data[0][0];
        let plan_text = std::fs::read_to_string(format!("wire/{plan}")).unwrap();
        let steps = ["first", "start"].into_iter().chain(plan_text.lines().map(|l| l.split_once(' ').unwrap().0));
        assert!(expected.iter().map(|(op, _)| op.as_str()).eq(steps), "incomplete {plan}");
        for (i, (op, _)) in expected.iter().enumerate() {
            if (plan == "fling" && op != "fling") || (plan == "idle" && op != "steady") {
                continue;
            }
            let label = format!("{app}/{op}");
            let mut cells = vec![];
            for key in cols {
                let [q, o] = data.each_ref().map(|runs| {
                    runs.iter()
                        .filter_map(|r| {
                            assert_eq!(r.len(), expected.len());
                            assert_eq!(r[i].0, *op);
                            metric(&r[i].1, key)
                        })
                        .collect::<Vec<_>>()
                });
                let show = |values: &[f64]| if values.len() == 3 { range(values) } else { "—".into() };
                let cell = format!("{} / {}", show(&q), show(&o));
                if above(&q, &o) {
                    over.push_str(&format!("| {label} | {key} | {cell} |\n"));
                }
                cells.push(cell);
            }
            all.push_str(&format!("| {label} | {} |\n", cells.join(" | ")));
        }
    }
    println!("| Operation | Above Qt | Qt / ours |\n|---|---|---|\n{over}");
    println!("| Operation | {} |\n|---|{}\n{all}", cols.join(" | "), "---|".repeat(cols.len()));
}

#[test]
fn separate_ranges_only() {
    assert!(!above(&[1., 2., 3.], &[3., 4., 5.]));
    assert!(above(&[1., 2., 3.], &[4., 4., 5.]));
    assert!(!above(&[1., 2., 3.], &[4., 5.]));
    let mut c = Counts::from([("requests".into(), 7)]);
    assert_eq!(metric(&c, "voluntary"), None);
    assert_eq!(metric(&c, "requests/frame"), None);
    c.insert("frames".into(), 2);
    assert_eq!(metric(&c, "requests/frame"), Some(3.5));
}

/// Distribution-free interval for the median paired difference. With 32 pairs
/// the 10th and 23rd order statistics cover at least 95% under independent sampling.
pub fn timings(base: &Path) {
    let mut pairs = Vec::new();
    for i in 1..=32 {
        let [before, after] = ["Old", "New"].map(|build| {
            let path = base.join(format!("shell-ours-menu{build}{i}"));
            assert!(!path.join("trace").exists());
            read(&path).into_iter().find(|(step, _)| step == "context-open").expect("missing context step").1
        });
        pairs.push([before, after]);
    }
    for key in ["layer.dms:bar-editor.firstAttachUs", "editor.releaseToAttachUs"] {
        let mut deltas = Vec::new();
        let mut values = [Vec::new(), Vec::new()];
        for pair in &pairs {
            for i in 0..2 {
                values[i].push(pair[i][key] as f64 / 1000.);
            }
            deltas.push((pair[1][key] - pair[0][key]) as f64 / 1000.);
        }
        deltas.sort_by(f64::total_cmp);
        let middle = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            (v[15] + v[16]) / 2.
        };
        println!(
            "{key} in ms, old and new medians {:.3} / {:.3}, median paired change {:+.3}, interval [{:+.3}, {:+.3}]",
            middle(values[0].clone()),
            middle(values[1].clone()),
            middle(deltas.clone()),
            deltas[9],
            deltas[22]
        );
    }
}
