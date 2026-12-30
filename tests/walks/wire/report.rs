// SPDX-License-Identifier: LGPL-3.0-only
//! Reduce consecutive log intervals with a persistent model of client state.
mod closing;
mod context;
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set},
    env, fs,
    path::Path,
};
type Counts = Map<String, i64>;
fn add(c: &mut Counts, key: &str, n: i64) {
    *c.entry(key.into()).or_default() += n
}
fn count(c: &mut Counts, key: &str) {
    add(c, key, 1)
}
fn number(s: &str) -> i64 {
    s.parse().unwrap()
}
type Rect = [i64; 4];
// Sweep disjoint strips. Full damage commonly uses INT_MAX, even for a cursor.
fn area(rects: &[Rect], (w, h): (i64, i64)) -> i64 {
    let mut xs = vec![];
    let mut boxes = vec![];
    for &[x, y, a, b] in rects {
        let (l, t, r, d) = (x.max(0), y.max(0), (x + a).min(w), (y + b).min(h));
        if l < r && t < d {
            xs.extend([l, r]);
            boxes.push([l, t, r, d]);
        }
    }
    xs.sort_unstable();
    xs.dedup();
    xs.windows(2)
        .map(|p| {
            let mut ys =
                boxes.iter().filter(|b| b[0] <= p[0] && b[2] >= p[1]).map(|b| (b[1], b[3])).collect::<Vec<_>>();
            ys.sort_unstable();
            let (mut end, mut sum) = (0, 0);
            for (a, b) in ys {
                sum += (b - end.max(a)).max(0);
                end = end.max(b)
            }
            sum * (p[1] - p[0])
        })
        .sum()
}
#[derive(Default)]
struct Surface {
    pending: Option<String>,
    size: (i64, i64),
    damage: Vec<Rect>,
}
#[derive(Default)]
struct Wire {
    surfaces: Map<String, Surface>,
    buffers: Map<String, (i64, i64)>,
    regions: Map<String, String>,
    last: Map<(String, String), String>,
    objects: Map<String, String>,
    callbacks: Map<String, String>,
    done: Set<String>,
}
fn ident(s: &str) -> &str {
    s.rsplit_once('@').map_or(s, |x| x.1)
}
impl Wire {
    fn remove(&mut self, id: &str, c: &mut Counts) {
        if let Some(kind) = self.objects.remove(id) {
            count(c, "retired");
            count(c, &format!("retired.{kind}"));
            self.last.retain(|(k, _), _| k != id);
            self.regions.remove(id);
            self.buffers.remove(id);
            self.surfaces.remove(id);
            if let Some(s) = self.callbacks.remove(id)
                && s != "sync"
            {
                count(c, "frame.cancelled")
            }
        }
    }
    fn line(&mut self, line: &str, c: &mut Counts) -> bool {
        if let Some(thread) = line.strip_prefix("dux-trim ") {
            count(c, "heap.trim");
            if !thread.contains(char::is_whitespace) {
                count(c, &format!("heap.trim.{thread}"));
            }
        }
        if let Some((_, s)) = line.split_once("dux-frame passes=") {
            count(c, "renderer.submitSites");
            let passes = s.split(' ').next().unwrap();
            if !passes.is_empty() && passes.as_bytes()[0].is_ascii_digit() {
                add(c, "renderer.passes", passes.split(',').count() as i64)
            }
        }
        let Some((_, body)) = line.split_once("] ") else { return false };
        let body = body.trim_start();
        let req = body.starts_with("-> ");
        let Some((target, args)) = body.trim_start_matches("-> ").split_once('(') else { return false };
        let Some((obj, method)) = target.split_once('.') else { return false };
        let Some((kind, id)) = obj.split_once('@') else { return false };
        let args = args.split(')').next().unwrap();
        let parts = args.split(", ").collect::<Vec<_>>();
        let mut frame = false;
        if !req {
            if matches!(
                (kind, method),
                ("wl_pointer", "motion" | "button" | "axis") | ("wl_keyboard", "key") | ("xdg_toplevel", "configure")
            ) {
                count(c, &format!("event.{kind}.{method}"));
            }
            if kind == "wl_callback" && method == "done" {
                if let Some(s) = self.callbacks.remove(id) {
                    if s == "sync" {
                        count(c, "sync.done")
                    } else {
                        count(c, "frame.done");
                        if !self.done.insert(s) {
                            count(c, "frame.noDrawBeforeNext")
                        }
                    }
                }
                self.remove(id, c);
            }
            if kind == "wp_presentation_feedback" && matches!(method, "presented" | "discarded") {
                self.remove(id, c)
            }
            return false;
        }
        count(c, "requests");
        count(c, &format!("wl.{kind}.{method}"));
        if let Some((_, new)) = args.split_once("new id ") {
            let object = new.split(',').next().unwrap();
            if let Some((ty, n)) = object.split_once('@') {
                let ty = if ty == "[unknown]" { parts[1].trim_matches('"') } else { ty };
                self.remove(n, c);
                self.objects.insert(n.into(), ty.into());
                count(c, "created");
                count(c, &format!("new.{ty}"));
                if ty == "wl_callback" {
                    self.callbacks.insert(n.into(), if method == "sync" { "sync" } else { id }.into());
                }
                if ty == "wl_buffer" && kind == "zwp_linux_buffer_params_v1" && method == "create_immed" {
                    self.buffers.insert(n.into(), (number(parts[1]), number(parts[2])));
                }
                if ty == "wl_buffer" && method == "create_buffer" {
                    self.buffers.insert(n.into(), (number(parts[2]), number(parts[3])));
                    add(c, "buffer.bytes", number(parts[3]) * number(parts[4]))
                }
                if ty == "wl_shm_pool" {
                    add(c, "pool.bytes", number(parts[2]))
                }
                if ty == "wl_region" {
                    self.regions.insert(n.into(), String::new());
                }
            }
        }
        if method.starts_with("set_") {
            let value = if args.starts_with("wl_region@") {
                self.regions.get(ident(args)).cloned().unwrap_or_else(|| args.into())
            } else {
                args.into()
            };
            if self.last.insert((id.into(), method.into()), value.clone()).as_ref() == Some(&value) {
                count(c, "repeated");
                count(c, &format!("repeat.{kind}.{method}"))
            }
        }
        if kind == "wl_region" && matches!(method, "add" | "subtract") {
            self.regions.entry(id.into()).or_default().push_str(&format!("{method}({args})"))
        }
        if kind == "wl_surface" {
            let s = self.surfaces.entry(id.into()).or_default();
            match method {
                "attach" => s.pending = Some(ident(parts[0]).into()),
                "damage_buffer" | "damage" => {
                    s.damage.push([number(parts[0]), number(parts[1]), number(parts[2]), number(parts[3])])
                }
                "commit" => {
                    if let Some(buf) = s.pending.take() {
                        s.size = self.buffers.get(&buf).copied().unwrap_or_default();
                        frame = buf != "nil" && buf != "null";
                        if frame && s.size == (0, 0) {
                            count(c, "unknown.size")
                        }
                    }
                    if frame {
                        self.done.remove(id);
                    }
                    count(c, if frame { "frames" } else { "bare" });
                    let pixels = area(&s.damage, s.size);
                    if pixels > 0 && pixels == s.size.0 * s.size.1 {
                        count(c, "damage.full");
                        count(c, &format!("damage.full.{}x{}", s.size.0, s.size.1));
                    }
                    add(c, "damage", pixels);
                    s.damage.clear();
                }
                _ => (),
            }
        }
        if matches!(method, "destroy" | "release" | "unlock_and_destroy") {
            self.remove(id, c)
        }
        frame
    }
    fn scan(&mut self, text: &str, c: &mut Counts) {
        for line in text.lines() {
            self.line(line, c);
        }
        for ty in self.objects.values() {
            count(c, &format!("live.{ty}"))
        }
        add(c, "live", self.objects.len() as i64);
        add(c, "frame.pending", self.callbacks.values().filter(|s| *s != "sync").count() as i64);
    }
}
// A trace establishes ordering, not which condition the caller waited on.
// Count only synchronous-looking exchanges on the same thread.
fn exchanges(text: &str, c: &mut Counts) {
    let mut waiting = Map::new();
    for line in text.lines() {
        let Some((tid, body)) = line.split_once(' ') else { continue };
        if body.contains("write(2<") && body.contains("/client>") {
            if let Some((_, a)) = body.split_once("wl_display@1.sync(new id wl_callback@") {
                waiting.insert(tid, (a.split(')').next().unwrap(), false));
            } else if body.contains("]  -> ") {
                waiting.remove(tid);
            } else if let Some((_, a)) = body.split_once("] wl_callback@")
                && let Some((id, _)) = a.split_once(".done(")
                && waiting.get(tid).is_some_and(|x| x.0 == id)
                && waiting.remove(tid).unwrap().1
            {
                count(c, "sync.pollBeforeDone")
            }
        } else if let Some(state) = waiting.get_mut(tid)
            && body.contains("poll(")
            && body.contains("POLLIN")
            && !body.contains("tv_sec=0, tv_nsec=0")
        {
            state.1 = true
        }
    }
}
fn trace(text: &str, c: &mut Counts) {
    exchanges(text, c);
    let mut seen = Set::new();
    let mut pending = Map::new();
    for line in text.lines() {
        let Some((tid, rest)) = line.split_once(' ') else { continue };
        let Some((_, body)) = rest.trim_start().split_once(' ') else { continue };
        let body = body.trim_start();
        if body.starts_with("<... ") {
            if pending.remove(tid).is_some() && (body.contains("= 0 (Timeout)") || body.ends_with("= 0")) {
                count(c, "empty.poll")
            }
            continue;
        };
        let Some((name, args)) = body.split_once('(') else { continue };
        if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            continue;
        }
        if name == "write" && args.starts_with("2<") && args.contains("/client>") {
            count(c, "stderr");
            continue;
        }
        count(c, "syscalls");
        count(c, &format!("sys.{name}"));
        if matches!(name, "rename" | "renameat" | "renameat2") && args.contains("/quickshell/units/") {
            if args.contains(".unit-tmp") {
                count(c, "cache.unitRenames")
            } else if args.contains(".known.") {
                count(c, "cache.indexRenames")
            }
        }
        if name == "mmap" && args.contains("MAP_SHARED") {
            count(c, "map.shared");
            if let Some(len) = args.split(", ").nth(1).and_then(|s| s.parse().ok()) {
                add(c, "map.bytes", len);
            }
            if args.contains("</memfd:allocation fd>") {
                count(c, "map.allocationFd");
                if let Some((_, tail)) = args.split_once("</memfd:allocation fd>")
                    && let Some(offset) = tail.split(", ").nth(1)
                {
                    let offset = offset.split([')', ' ']).next().unwrap();
                    if !seen.insert(("offset", offset)) {
                        count(c, "map.reusedOffset")
                    }
                }
            }
        }
        if matches!(name, "ppoll" | "poll" | "epoll_pwait" | "epoll_wait" | "epoll_pwait2" | "pselect6" | "select") {
            if body.contains("= 0 (Timeout)") || body.ends_with("= 0") {
                count(c, "empty.poll")
            }
            if body.ends_with("<unfinished ...>") {
                pending.insert(tid, ());
            }
        }
        if name.starts_with("inotify_") {
            count(c, "inotify.control");
        }
        if matches!(name, "read" | "readv" | "pread64" | "preadv" | "preadv2") {
            if args.contains("anon_inode:inotify") || args.contains("anon_inode:[inotify]") {
                count(c, "inotify.read");
            }
            if let Some((_, fd)) = args.split_once('<')
                && fd.starts_with('/')
                && !fd.starts_with("/memfd:")
            {
                count(c, "file.read");
            }
        }
        if name == "inotify_add_watch" {
            count(c, "watch")
        }
        if matches!(name, "timerfd_settime" | "timer_settime" | "setitimer") {
            count(c, "timers")
        }
        let key = match name {
            "read" | "pread64" | "readv" => {
                args.split_once('<').and_then(|(_, s)| s.split_once('>')).map(|(p, _)| ("read", p))
            }
            "statx" | "newfstatat" | "stat" | "lstat" => args.split('"').nth(1).map(|p| ("stat", p)),
            _ => None,
        };
        if let Some((ty, p)) = key
            && p.starts_with('/')
            && !seen.insert((ty, p))
        {
            count(c, &format!("repeat.{ty}"))
        }
    }
}
fn field<'a>(s: &'a str, k: &str) -> &'a str {
    s.split_once(k).and_then(|(_, x)| x.split_whitespace().next()).unwrap_or_default()
}
fn bus(text: &str, ids: &str, c: &mut Counts) {
    let mut seen = Set::new();
    let mut msg = String::new();
    for l in text.lines().chain(["end"]) {
        if l.starts_with(' ') {
            if !msg.is_empty() {
                msg.push_str(l)
            }
            continue;
        }
        if !msg.is_empty() && !seen.insert(std::mem::take(&mut msg)) {
            count(c, "bus.repeat")
        }
        if !ids.split_whitespace().any(|id| id == field(l, "sender=")) {
            continue;
        }
        count(c, "messages");
        if l.starts_with("method call") {
            let key = format!("dbus.{}.{}", field(l, "destination="), field(l, "member="));
            count(c, &key);
            count(c, "calls");
            msg = format!("{key} {}", l.split_once("path=").map_or("", |x| x.1));
        }
    }
}
type Rows = Vec<(String, Counts)>;
fn cpu(path: &Path, n: usize) -> Counts {
    let mut sample = Counts::new();
    if let Ok(text) = fs::read_to_string(path.join(format!("cpu-{n}"))) {
        let (user, kernel) = text.trim().split_once(' ').unwrap();
        sample.insert("user_ticks".into(), number(user));
        sample.insert("system_ticks".into(), number(kernel));
        sample.insert("cpu_ticks".into(), number(user) + number(kernel));
    }
    if let Ok(text) = fs::read_to_string(path.join(format!("runtime-{n}"))) {
        for line in text.lines() {
            let mut fields = line.split_whitespace();
            let tid = fields.next().unwrap();
            for (key, value) in ["cpu_ns", "queued_ns", "slices"].into_iter().zip(fields) {
                sample.insert(format!("{key}.{tid}"), number(value));
            }
        }
    }
    sample
}
fn sched(path: &Path, n: usize, names: &mut Map<String, String>) -> Counts {
    let text = fs::read_to_string(path.join(format!("sched-{n}"))).unwrap_or_default();
    text.lines()
        .map(|l| {
            let (k, v) = l.split_once(' ').unwrap();
            let (v, name) = v.split_once(' ').unwrap();
            if !name.is_empty() {
                names.insert(k.to_owned(), name.to_owned());
            }
            (k.into(), number(v))
        })
        .collect()
}
fn first(wl: &str, sys: &str, logs: &[Vec<u8>; 4], ids: &[String; 2]) -> Counts {
    let mut c = Counts::new();
    let mut w = Wire::default();
    for line in wl.lines() {
        if w.line(line, &mut c) {
            let stamp = line.rsplit_once(']').unwrap().0.rsplit('[').next().unwrap();
            if !sys.is_empty() {
                let i = sys.find(&format!("[{stamp}]  -> wl_surface")).expect("missing commit stamp in strace");
                trace(&sys[..i], &mut c);
                let written = sys[..i].lines().next_back().unwrap();
                let time = written.split_whitespace().nth(1).unwrap().parse::<f64>().unwrap();
                for (idx, id) in ids.iter().enumerate() {
                    let text = String::from_utf8_lossy(&logs[idx + 2]);
                    let before = text
                        .lines()
                        .take_while(|l| field(l, "time=").parse::<f64>().ok().is_none_or(|t| t <= time))
                        .collect::<Vec<_>>()
                        .join("\n");
                    bus(&before, id, &mut c)
                }
            }
            return c;
        }
    }
    panic!("no buffered commit")
}
/// The client's send times, in microseconds. Keep separate surfaces separate.
fn openings(text: &str, c: &mut Counts) {
    let mut layers = Map::new();
    for line in text.lines() {
        let Some((stamp, request)) = line.split_once("]  -> ") else { continue };
        let Ok(ms) = stamp.trim_start_matches('[').trim().parse::<f64>() else { continue };
        let us = (ms * 1000.0).round() as i64;
        if request.contains(".get_layer_surface(")
            && let Some((_, tail)) = request.split_once(", wl_surface@")
            && let Some((id, args)) = tail.split_once(',')
            && let Some(name) = args.split('"').nth(1)
        {
            layers.insert(id, (name, us, None));
        }
        if let Some((id, _)) = request.strip_prefix("wl_surface@").and_then(|v| v.split_once(".attach(wl_buffer@"))
            && let Some((name, born, last)) = layers.get_mut(id)
        {
            // libwayland wraps its millisecond timestamp at 2^32 microseconds.
            let elapsed = |since: i64| (us - since).rem_euclid(1i64 << 32);
            if let Some(prev) = last.replace(us) {
                let gap = elapsed(prev);
                c.entry(format!("layer.{name}.secondAttachUs")).or_insert_with(|| elapsed(*born));
                let peak = c.entry(format!("layer.{name}.maxGapUs")).or_default();
                *peak = (*peak).max(gap);
            } else {
                c.insert(format!("layer.{name}.firstAttachUs"), elapsed(*born));
            }
        }
    }
}

#[test]
fn layer_time_excludes_other_surfaces() {
    let mut c = Counts::new();
    openings(
        r#"[  10.001]  -> zwlr_layer_shell_v1@10.get_layer_surface(new id zwlr_layer_surface_v1@9, wl_surface@7, nil, 3, "menu")
[  11.101]  -> wl_surface@8.attach(wl_buffer@2, 0, 0)
[  12.101]  -> wl_surface@7.attach(wl_buffer@4, 0, 0)
[  29.101]  -> wl_surface@7.attach(wl_buffer@5, 0, 0)"#,
        &mut c,
    );
    assert_eq!(c["layer.menu.firstAttachUs"], 2100);
    assert_eq!(c["layer.menu.secondAttachUs"], 19100);
    assert_eq!(c["layer.menu.maxGapUs"], 17000);
}
fn read(dir: &Path) -> Rows {
    let get = |s: &str| fs::read_to_string(dir.join(s)).unwrap_or_else(|e| panic!("{} {s} {e}", dir.display()));
    let logs = ["client", "trace", "bus", "system-bus"].map(|s| fs::read(dir.join(s)).unwrap_or_default());
    let ids = [get("bus.ids"), get("system-bus.ids")];
    let mut prev = [0usize; 5];
    let mut wire = Wire::default();
    let mut rows = Rows::new();
    let mut n = 0;
    let mut switches = Counts::new();
    let mut previous_cpu = Counts::new();
    for line in get("marks").lines() {
        let mut fields = line.split_whitespace();
        let label = fields.next().unwrap();
        let now: [usize; 5] = fields.map(|s| s.parse().unwrap()).collect::<Vec<_>>().try_into().unwrap();
        let part = |i: usize| String::from_utf8_lossy(&logs[i][prev[i + 1]..now[i + 1]]);
        let mut c = Counts::new();
        let wl = context::log(&part(0));
        let mut names = Map::new();
        let next = sched(dir, n, &mut names);
        let sample = cpu(dir, n);
        for (k, v) in &sample {
            let delta = v - previous_cpu.get(k).copied().unwrap_or(0);
            add(&mut c, k, delta);
            if let Some((key, tid)) = k.split_once('.') {
                add(&mut c, key, delta);
                if let Some(name) = names.get(tid) {
                    add(&mut c, &format!("{key}.name.{name}"), delta);
                }
            }
        }
        previous_cpu = sample;
        n += line.len() + 1;
        for (k, v) in &next {
            let d = v - switches.get(k).copied().unwrap_or(0);
            add(&mut c, "voluntary", d);
            if let Some(name) = names.get(k) {
                add(&mut c, &format!("switches.{name}"), d);
            }
            add(&mut c, &format!("thread.{k}"), d)
        }
        switches = next;
        wire.scan(&wl, &mut c);
        openings(&wl, &mut c);
        if label == "context-open" {
            match context::elapsed(&wl) {
                Ok(us) => add(&mut c, "editor.releaseToAttachUs", us),
                Err(why) => count(&mut c, &format!("editor.{why}")),
            }
        }
        if label != "_" {
            let sys = context::log(&part(1));
            if label == "start" {
                let mut initial = first(&wl, &sys, &logs, &ids);
                if let Ok(sample) = fs::read_to_string(dir.join("sched-first")) {
                    let switches = sample.lines().map(|l| number(l.split_whitespace().nth(1).unwrap())).sum();
                    add(&mut initial, "voluntary", switches);
                }
                rows.push(("first".into(), initial))
            }
            trace(&sys, &mut c);
            for (i, id) in ids.iter().enumerate() {
                bus(&part(i + 2), id, &mut c)
            }
            if !matches!(label, "start" | "output-add" | "scale") && !dir.join("timed").exists() {
                add(&mut c, "changed", number(&get(&format!("{label}.pixels"))))
            }
            add(&mut c, "ms", (now[0] - prev[0]) as i64);
            rows.push((label.into(), c))
        }
        prev = now;
    }
    rows
}
fn median(mut a: Vec<f64>) -> f64 {
    a.sort_by(f64::total_cmp);
    a[a.len() / 2]
}
fn show(v: f64) -> String {
    if v.fract() == 0. { format!("{v:.0}") } else { format!("{v:.2}") }
}
fn range(a: &[f64]) -> String {
    let min = a.iter().copied().fold(f64::INFINITY, f64::min);
    let max = a.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if min == max { show(min) } else { format!("{}–{}", show(min), show(max)) }
}
fn main() {
    let args = env::args().collect::<Vec<_>>();
    let base = std::path::PathBuf::from(env::var("WALK_DIR").unwrap()).join("runs");
    if let Some(d) = args.get(1) {
        if d == "--timings" {
            return closing::timings(&base);
        }
        if d == "--closing" {
            return closing::table(&base);
        }
        for (name, c) in read(&base.join(d)) {
            for (k, v) in c {
                println!("{name}\t{k}\t{v}")
            }
        }
        return;
    }
    let mut table = String::new();
    let mut worst = vec![];
    println!("step\tmetric\tQt runs\tours runs\tQt range\tours range\tdelta medians");
    for (app, prefix) in
        [("shell", "idle"), ("shell", "s"), ("calendar", "calendar"), ("files", "f"), ("files", "fling")]
    {
        let runs = ["qt", "ours"]
            .map(|side| (1..=3).map(|i| read(&base.join(format!("{app}-{side}-{prefix}{i}")))).collect::<Vec<_>>());
        for (idx, (op, _)) in runs[0][0].iter().enumerate() {
            if prefix == "idle" && op != "steady" {
                continue;
            }
            if prefix == "fling" && op != "fling" {
                continue;
            }
            let label = if op == "idle" { "shell/cold-idle".into() } else { format!("{app}/{op}") };
            let mut keys = Set::new();
            assert!(runs.iter().flatten().all(|r| r.len() == runs[0][0].len()), "different plan lengths");
            for side in &runs {
                for r in side {
                    assert_eq!(r[idx].0, *op);
                    let c = &r[idx].1;
                    let n = |k: &str| c.get(k).copied().unwrap_or_default();
                    assert_eq!(n("frames") + n("bare"), n("wl.wl_surface.commit"), "{label}");
                    assert_eq!(n("unknown.size"), 0, "{label}: cannot clip damage");
                    if op == "start" {
                        assert!(n("syscalls") > 0, "{label}: no syscall trace")
                    }
                    keys.extend(r[idx].1.keys().cloned())
                }
            }
            let cols = [
                "requests",
                "frames",
                "req/frame",
                "bare",
                "wl.wl_surface.attach",
                "damage",
                "changed",
                "new.wl_buffer",
                "new.wl_shm_pool",
                "syscalls",
                "calls",
            ];
            keys.extend(cols.map(String::from));
            keys.extend(
                [
                    "syscalls",
                    "damage",
                    "bare",
                    "calls",
                    "new.wl_buffer",
                    "map.shared",
                    "repeated",
                    "wl.wl_display.sync",
                ]
                .map(|k| format!("{k}/frame")),
            );
            let mut cells = Map::new();
            for key in keys {
                if key == "changed" && matches!(op.as_str(), "first" | "output-add" | "scale") {
                    continue;
                }
                if op == "start" && key == "changed" {
                    continue;
                }
                let mut values = [vec![], vec![]];
                for (i, side) in runs.iter().enumerate() {
                    for r in side {
                        let c = &r[idx].1;
                        let get = |k: &str| *c.get(k).unwrap_or(&0) as f64;
                        if let Some(k) = key.strip_suffix("/frame") {
                            if get("frames") > 0. {
                                values[i].push(get(if k == "req" { "requests" } else { k }) / get("frames"))
                            }
                        } else {
                            values[i].push(get(&key))
                        }
                    }
                }
                let [q, o] = values;
                if q.len() != 3 || o.len() != 3 {
                    continue;
                }
                if key.starts_with("renderer.") {
                    println!(
                        "{label}\t{key}\t—\t{}\t—\t{}\t—",
                        o.iter().map(|v| show(*v)).collect::<Vec<_>>().join(","),
                        range(&o)
                    );
                    continue;
                }
                let d = median(o.clone()) - median(q.clone());
                let pair = format!("{} / {} / {}{}", range(&q), range(&o), if d > 0. { "+" } else { "" }, show(d));
                cells.insert(key.clone(), pair.clone());
                let raw = |a: &[f64]| a.iter().map(|v| show(*v)).collect::<Vec<_>>().join(",");
                println!("{label}\t{key}\t{}\t{}\t{}\t{}\t{d:+.2}", raw(&q), raw(&o), range(&q), range(&o));
                if key == "requests" && d > 0. && op != "first" {
                    worst.push((d as i64, label.clone(), pair))
                }
            }
            table.push_str(&format!(
                "| {label} | {} |\n",
                cols.map(|k| cells.get(k).map_or("—", String::as_str)).join(" | ")
            ));
        }
    }
    worst.sort_by(|a, b| b.cmp(a));
    eprintln!("| Operation | Extra Wayland requests, by median |\n|---|---:|");
    for (d, l, _) in worst.into_iter().take(10) {
        eprintln!("| {l} | +{d} |")
    }
    eprintln!(
        "\n| Step | Requests | Buffered commits | Requests/frame | Other commits | Attach | Damage px | Changed px | Buffers | Pools | Syscalls | Bus calls |\n|---|---|---|---|---|---|---|---|---|---|---|---|\n{table}"
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn union() {
        assert_eq!(area(&[[-2, 0, 6, 5], [2, 1, 7, 10]], (6, 5)), 28);
        assert_eq!(area(&[[0, 0, i32::MAX.into(), i32::MAX.into()]], (40, 20)), 800)
    }
    #[test]
    fn across_steps() {
        let mut w = Wire::default();
        let mut c = Counts::new();
        w.scan("[1]  -> wl_shm_pool@8.create_buffer(new id wl_buffer@9, 0, 3, 5, 12, 0)\n[2]  -> wl_surface@3.attach(wl_buffer@9, 0, 0)\n[3]  -> wl_surface@3.set_buffer_scale(1)",&mut c);
        c.clear();
        w.scan("[4]  -> wl_surface@3.damage_buffer(0, 0, 2147483647, 2147483647)\n[5]  -> wl_surface@3.commit()\n[6]  -> wl_surface@3.commit()\n[7]  -> wl_surface@3.set_buffer_scale(1)",&mut c);
        assert_eq!((c["damage"], c["frames"], c["bare"], c["repeated"]), (15, 1, 1, 1));
    }
}
#[test]
fn sync_is_not_a_wait() {
    let mut c = Counts::new();
    exchanges(
        "4 1 write(2</run/client>, \"[1]  -> wl_display@1.sync(new id wl_callback@3)\")\n4 2 write(2</run/client>, \"[2] wl_callback@3.done(0)\")",
        &mut c,
    );
    assert!(c.is_empty());
    exchanges(
        "4 1 write(2</run/client>, \"[1]  -> wl_display@1.sync(new id wl_callback@3)\")\n4 2 ppoll([{events=POLLIN}], 1, NULL) = 1\n4 3 write(2</run/client>, \"[3] wl_callback@3.done(1)\")",
        &mut c,
    );
    assert_eq!(c["sync.pollBeforeDone"], 1);
}
#[test]
fn duplicate_bus_calls() {
    let line =
        "method call time=1 sender=:1.4 -> destination=x serial=2 path=/y; interface=z; member=Go\n   string \"arg\"\n";
    let mut c = Counts::new();
    bus(&format!("{line}{line}{}", line.replace("arg", "other")), ":1.4", &mut c);
    assert_eq!((c["calls"], c["bus.repeat"]), (3, 1));
}
#[test]
fn syscalls() {
    let mut c = Counts::new();
    trace(
        "2 0 ppoll([], 0, NULL <unfinished ...>\n3     0 read(8</x>, \"a\", 1) = 1\n3 1 read(8</x>, \"\", 1) = 0\n2 1 <... ppoll resumed>) = 0 (Timeout)\n3 2 write(2</x/client>, \"debug\", 5) = 5",
        &mut c,
    );
    assert_eq!((c["syscalls"], c["repeat.read"], c["empty.poll"]), (3, 1, 1));
}

#[test]
fn copied_regions_and_id_reuse() {
    let mut w = Wire::default();
    let mut c = Counts::new();
    for region in [8, 9] {
        w.scan(&format!("[1]  -> wl_compositor@2.create_region(new id wl_region@{region})\n[2]  -> wl_region@{region}.add(0, 0, 8, 6)\n[3]  -> wl_surface@3.set_input_region(wl_region@{region})\n[4]  -> wl_region@{region}.destroy()"),&mut c);
    }
    assert_eq!(c["repeat.wl_surface.set_input_region"], 1);
    assert_eq!(c["live"], 0);
}
#[test]
fn callbacks_in_different_intervals() {
    let mut w = Wire::default();
    let mut c = Counts::new();
    w.scan("[1]  -> wl_surface@2.frame(new id wl_callback@8)\n[2]  -> wl_display@1.sync(new id wl_callback@9)", &mut c);
    assert_eq!(c["frame.pending"], 1);
    c.clear();
    w.scan("[3] wl_callback@9.done(12)\n[4] wl_callback@8.done(13)", &mut c);
    assert_eq!((c["frame.pending"], c["sync.done"], c["frame.done"], c["live"]), (0, 1, 1, 0));
}
#[test]
fn dma_buf_damage() {
    let mut w = Wire::default();
    let mut c = Counts::new();
    w.scan("[1]  -> zwp_linux_buffer_params_v1@6.create_immed(new id wl_buffer@9, 48, 32, 875713089, 0)\n[2]  -> wl_surface@3.attach(wl_buffer@9, 0, 0)\n[3]  -> wl_surface@3.damage_buffer(0, 0, 2147483647, 2147483647)\n[4]  -> wl_surface@3.commit()",&mut c);
    assert_eq!((c["new.wl_buffer"], c["damage"]), (1, 48 * 32));
    assert!(!c.contains_key("pool.bytes"));
}

#[test]
fn unit_and_index_renames_are_separate() {
    let mut c = Counts::new();
    trace(
        "2 0 renameat(4, \"/quickshell/units/a.0.unit-tmp\", 4, \"a.unit\") = 0\n2 1 renameat(4, \"/quickshell/units/b.known.1.tmp\", 4, \"b.known\") = 0\n2 2 renameat(4, \"/mesa_shader_cache/a.tmp\", 4, \"a\") = 0",
        &mut c,
    );
    assert_eq!((c["sys.renameat"], c["cache.unitRenames"], c["cache.indexRenames"]), (3, 1, 1));
}

#[test]
fn task_samples_keep_names() {
    let path = env::temp_dir().join(format!("wire-sched-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    fs::write(path.join("sched-42"), "81 90 llvmpipe-1\n").unwrap();
    let mut names = Map::new();
    let sample = sched(&path, 42, &mut names);
    assert!(cpu(&path, 42).is_empty());
    fs::write(path.join("cpu-42"), "4 3\n").unwrap();
    fs::write(path.join("runtime-42"), "81 543 123 99\n").unwrap();
    let ticks = cpu(&path, 42);
    assert_eq!((ticks["cpu_ticks"], ticks["cpu_ns.81"], ticks["slices.81"]), (7, 543, 99));
    fs::remove_dir_all(path).unwrap();
    assert_eq!(sample["81"], 90);
    assert_eq!(names["81"], "llvmpipe-1");
}

#[test]
fn trim_interleaved_with_wayland_log() {
    let mut c = Counts::new();
    Wire::default().scan("dux-trim qml\ndux-trim [123.0]  -> wl_surface@3.commit()\n", &mut c);
    assert_eq!((c["heap.trim"], c["heap.trim.qml"], c["requests"]), (2, 1, 1));
    assert!(c.keys().all(|k| !k.contains(char::is_whitespace)));
}

#[test]
fn idle_reads() {
    let mut c = Counts::new();
    trace(
        "1 0 read(8<anon_inode:inotify>, 0, 64) = -1 EAGAIN\n1 1 read(9</proc/stat>, 0, 64) = 64\n1 2 read(3</memfd:allocation fd>, 0, 1) = 1\n1 3 inotify_rm_watch(8, 1) = 0",
        &mut c,
    );
    assert_eq!((c["inotify.read"], c["file.read"], c["inotify.control"]), (1, 1, 1));
}

#[test]
fn stream_counts_input_and_whole_damage_once() {
    let mut c = Counts::new();
    Wire::default().scan(
        "[1] wl_pointer@3.motion(5, 1, 2)\n[2]  -> wl_shm_pool@4.create_buffer(new id wl_buffer@7, 0, 80, 60, 320, 0)\n[3]  -> wl_surface@2.attach(wl_buffer@7, 0, 0)\n[4]  -> wl_surface@2.damage_buffer(0, 0, 40, 60)\n[5]  -> wl_surface@2.damage_buffer(30, 0, 50, 60)\n[6]  -> wl_surface@2.commit()",
        &mut c,
    );
    assert_eq!((c["event.wl_pointer.motion"], c["damage"], c["damage.full.80x60"]), (1, 4800, 1));
}
