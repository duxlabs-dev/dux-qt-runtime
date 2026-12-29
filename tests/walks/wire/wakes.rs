// SPDX-License-Identifier: LGPL-3.0-only
//! Chronology of wait returns, not a scheduler trace. Keep the output private.
use std::{collections::HashMap, env, fs, path::PathBuf};

fn main() {
    let dir = PathBuf::from(env::args_os().nth(1).expect("run directory"));
    let trace = fs::read(dir.join("trace")).unwrap();
    let client = fs::read(dir.join("client")).unwrap();
    let mut pending = HashMap::new();
    let mut arms = HashMap::new();
    let mut names = HashMap::new();
    let (mut t, mut c) = (0, 0);
    for mark in fs::read_to_string(dir.join("marks")).unwrap().lines() {
        let mut cols = mark.split_whitespace();
        let step = cols.next().unwrap();
        let end_c = cols.nth(1).unwrap().parse::<usize>().unwrap();
        let end_t = cols.next().unwrap().parse::<usize>().unwrap();
        for line in String::from_utf8_lossy(&client[c..end_c]).lines() {
            if let Some((id, site)) = line.strip_prefix("dux-arm ").and_then(|s| s.split_once(' ')) {
                arms.insert(id.to_owned(), site.to_owned());
            } else if let Some(id) = line.strip_prefix("dux-fire ") {
                println!("{step}\tfire\t{}", arms.remove(id).as_deref().unwrap_or("?"));
            } else if let Some(site) = line.strip_prefix("dux-tick ") {
                println!("{step}\ttick\t{site}");
            }
        }
        for line in String::from_utf8_lossy(&trace[t..end_t]).lines() {
            let Some((tid, rest)) = line.split_once(' ') else { continue };
            let Some((time, call)) = rest.trim_start().split_once(' ') else { continue };
            let joined;
            let mut start = time;
            let call = if let Some(first) = call.strip_suffix("<unfinished ...>") {
                pending.insert(tid.to_owned(), (time.to_owned(), first.to_owned()));
                continue;
            } else if let Some((_, tail)) = call.split_once(" resumed>") {
                let Some((stamp, head)) = pending.remove(tid) else { continue };
                joined = (stamp, head + tail);
                start = &joined.0;
                &joined.1
            } else {
                call
            };
            if let Some(name) = call.strip_prefix("prctl(PR_SET_NAME, \"").and_then(|s| s.split('"').next()) {
                names.insert(tid.to_owned(), name.to_owned());
            }
            let Some((args, result)) = call.rsplit_once(" = ") else { continue };
            if args.starts_with("clone")
                && let Some(child) = result.split_whitespace().next()
                && child.parse::<u32>().is_ok()
            {
                let parent = names.get(tid).cloned().unwrap_or_else(|| "-".into());
                names.entry(child.to_owned()).or_insert(parent);
            }
            let name = names.get(tid).map_or("-", String::as_str);
            let kind = if args.starts_with("ppoll(") || args.starts_with("poll(") {
                if result.starts_with("-1 ") {
                    "interrupted"
                } else if result.starts_with("0 ") {
                    if args.contains("tv_sec=0, tv_nsec=0}") {
                        continue;
                    }
                    "timeout"
                } else {
                    "ready"
                }
            } else if args.starts_with("futex(") && args.contains("FUTEX_WAIT") && !result.contains("EAGAIN") {
                "wait"
            } else if args.starts_with("futex(") && args.contains("FUTEX_WAKE") && !result.starts_with("0 ") {
                "wake"
            } else if args.starts_with("write(2<") && (args.contains("dux-") || args.contains("] ")) {
                "log"
            } else if args.starts_with("recv")
                || args.starts_with("send")
                || args.starts_with("write(")
                || args.starts_with("read(")
                || args.starts_with("clone")
                || args.starts_with("epoll_")
            {
                "io"
            } else {
                continue;
            };
            println!("{step}\t{kind}\t{tid}\t{name}\t{start}\t{result}\t{args}");
        }
        (t, c) = (end_t, end_c);
    }
}
