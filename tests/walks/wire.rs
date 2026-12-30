// SPDX-License-Identifier: LGPL-3.0-only
//! Run from tests/walks. See README for the private fixtures and report.
#[path = "wire/context.rs"]
mod context;
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
fn pause(ms: u64) {
    sleep(Duration::from_millis(ms))
}
fn wait(mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed().as_secs() < 30, "timeout");
        pause(25)
    }
}
fn socket(dir: &Path, prefix: &str) -> String {
    fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path().display().to_string())
        .find(|s| s.rsplit('/').next().unwrap().starts_with(prefix) && !s.ends_with(".lock"))
        .unwrap_or_default()
}
fn command(name: &str, vars: &std::collections::BTreeMap<String, String>, home: &Path) -> Command {
    let mut c = Command::new(name);
    c.env_clear().envs(vars).current_dir(home).stdin(Stdio::null());
    c
}
#[derive(Default)]
struct Group(Vec<Child>);
impl Group {
    fn start(&mut self, c: &mut Command, log: &Path) -> u32 {
        let f = fs::File::create(log).unwrap();
        let p = c.stdout(f.try_clone().unwrap()).stderr(f).spawn().unwrap();
        let id = p.id();
        self.0.push(p);
        id
    }
}
impl Drop for Group {
    fn drop(&mut self) {
        for p in self.0.iter_mut().rev() {
            let _ = p.kill();
            let _ = p.wait();
        }
    }
}
fn main() {
    let args = env::args().collect::<Vec<_>>();
    let (app, side, label) = (&args[1], &args[2], &args[3]);
    assert!(label.chars().all(|c| c.is_ascii_alphanumeric()));
    assert!(matches!(side.as_str(), "qt" | "ours"));
    let (daemon, prefix) = match app.as_str() {
        "shell" => ("dms", "dms-"),
        "calendar" => ("dcal", "dankcal-"),
        "files" => ("dfiles", "dfiles-"),
        _ => panic!(),
    };
    let walk = env::var("WALK_DIR").unwrap();
    let sway = env::var("SWAY_PREFIX").unwrap();
    let base = PathBuf::from(format!("{walk}/runs/{app}-{side}-{label}"));

    let dir = base.join("r");
    let home = base.join("home");
    let xdg = base.join("xdg");
    let run = dir.to_str().unwrap();
    // Re-enter the private copy only after sandbox.py has installed Landlock.
    if env::current_exe().unwrap() != base.join("wire") {
        use std::os::unix::{fs::DirBuilderExt, process::CommandExt};
        fs::DirBuilder::new().mode(0o700).create(&base).unwrap();
        for d in [&dir, &home, &xdg] {
            fs::create_dir(d).unwrap()
        }

        if let Ok(seed) = env::var("WALK_UNITS_FROM") {
            assert!(side == "ours" && !seed.is_empty() && seed.chars().all(|c| c.is_ascii_alphanumeric()));
            let units = "cache/quickshell/units";
            let from = PathBuf::from(format!("{walk}/runs/{app}-{side}-{seed}/xdg")).join(units);
            let to = xdg.join(units);
            fs::create_dir_all(&to).unwrap();
            let mut copied = 0;
            for entry in fs::read_dir(from).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_file()
                    && entry.path().extension().is_some_and(|ext| ext == "unit" || ext == "known")
                {
                    fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
                    copied += 1;
                }
            }
            assert!(copied > 0);
            eprintln!("Seeded {copied} unit cache files from {seed}");
        }

        fs::copy(env::current_exe().unwrap(), base.join("wire")).unwrap();
        let err = Command::new("/usr/bin/python3").args(["-I", "-B", "sandbox.py"]).arg(&base).args(&args[1..]).exec();
        panic!("cannot start guarded wire run: {err}");
    }
    assert!(
        matches!(fs::read_dir(base.parent().unwrap()), Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied),
        "wire refused: the parent of the run must be inaccessible"
    );
    assert!(
        fs::read_to_string("/proc/self/status").unwrap().lines().any(|s| s.split_whitespace().eq(["NoNewPrivs:", "1"]))
    );
    let config = format!("{walk}/src/{app}");
    let mut vars = std::collections::BTreeMap::new();
    let arch_icd = format!("/usr/share/vulkan/icd.d/lvp_icd.{}.json", env::consts::ARCH);
    let icd = if Path::new(&arch_icd).is_file() { arch_icd } else { "/usr/share/vulkan/icd.d/lvp_icd.json".into() };
    for (k, v) in [
        ("HOME", home.display().to_string()),
        ("PATH", format!("{walk}/bin/quiet:{walk}/bin:/usr/bin:/bin")),
        ("XDG_RUNTIME_DIR", run.into()),
        ("TMPDIR", run.into()),
        ("WALK_DIR", walk.clone()),
        ("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={run}/bus")),
        ("DBUS_SYSTEM_BUS_ADDRESS", format!("unix:path={run}/system-bus")),
        ("VK_DRIVER_FILES", icd),
        ("LP_NUM_THREADS", "3".into()),
        ("LIBGL_ALWAYS_SOFTWARE", "1".into()),
        ("LANG", "C.UTF-8".into()),
        ("USER", "walk".into()),
        ("TZ", "UTC".into()),
        ("XDG_SESSION_TYPE", "wayland".into()),
        ("XDG_CURRENT_DESKTOP", "sway".into()),
        ("QT_QPA_PLATFORM", "wayland".into()),
        ("QS_ICON_THEME", "Adwaita".into()),
        ("DMS_DISABLE_HOT_RELOAD", "1".into()),
        ("PIPEWIRE_RUNTIME_DIR", run.into()),
    ] {
        vars.insert(k.to_owned(), v);
    }
    for k in ["config", "data", "cache", "state"] {
        vars.insert(format!("XDG_{}_HOME", k.to_uppercase()), xdg.join(k).display().to_string());
    }
    if app == "shell" {
        vars.insert("XDG_DATA_DIRS".into(), format!("{walk}/shelldata"));
    }
    let mut group = Group::default();
    let cmd = |name: &str| command(name, &vars, &home);
    assert!(
        cmd("python3")
            .current_dir(env::current_dir().unwrap())
            .args([
                "-B",
                "-c",
                &format!("from specs import *; from pathlib import Path; {app}(Path(os.environ['HOME']))")
            ])
            .status()
            .unwrap()
            .success()
    );
    for name in ["bus", "system-bus"] {
        let path = dir.join(format!("{name}.conf"));
        fs::write(
            &path,
            fs::read_to_string("bus.conf").unwrap().replace("RUN", run).replace("/bus<", &format!("/{name}<")),
        )
        .unwrap();
        group.start(
            cmd("dbus-daemon")
                .env("LD_PRELOAD", format!("{walk}/bin/libwalkfixture.so"))
                .arg("--nofork")
                .arg(format!("--config-file={}", path.display())),
            &base.join(format!("{name}.log")),
        );
        wait(|| dir.join(name).exists());
    }
    let libs = env::var("SWAY_LIBS").unwrap_or_else(|_| format!("{sway}/lib/{}-linux-gnu", env::consts::ARCH));
    let scenario = args.get(4).unwrap_or(app).as_str();
    let touch = scenario == "fling";
    let mut finger = None;
    if touch {
        let mut p = cmd(&format!("{walk}/bin/walktouch"))
            .arg(dir.join("touch"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        finger = Some((p.stdin.take().unwrap(), BufReader::new(p.stdout.take().unwrap())));
        group.0.push(p);
        wait(|| dir.join("touch").exists());
    }
    let mut compositor = cmd(&format!("{sway}/bin/sway"));
    let audit_click = matches!(scenario, "clicks" | "instant");
    if audit_click {
        compositor.env("WAYLAND_DEBUG", "server");
    }
    compositor.env("WLR_RENDERER", "pixman");
    group.start(
        compositor
            .env("LD_LIBRARY_PATH", &libs)
            .env("LD_PRELOAD", format!("{walk}/bin/libwalkfixture.so"))
            .env("WAYLAND_DISPLAY", dir.join("touch"))
            .env("WLR_BACKENDS", if touch { "headless,wayland" } else { "headless" })
            .env("WLR_LIBINPUT_NO_DEVICES", "1")
            .args(["--unsupported-gpu", "-c"])
            .arg(fs::canonicalize("host.conf").unwrap()),
        &base.join("sway"),
    );
    wait(|| !socket(&dir, "wayland-").is_empty() && !socket(&dir, "sway-ipc.").is_empty());
    vars.insert("WAYLAND_DISPLAY".into(), socket(&dir, "wayland-"));
    vars.insert("SWAYSOCK".into(), socket(&dir, "sway-ipc."));
    let cmd = |name: &str| command(name, &vars, &home);
    let mut driver =
        cmd(&format!("{walk}/bin/walkdrive")).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut input = driver.stdin.take().unwrap();
    let mut reply = BufReader::new(driver.stdout.take().unwrap());
    group.0.push(driver);
    let mut say = |s: &str| {
        if audit_click {
            eprintln!("send {s}");
        }
        writeln!(input, "{s}").unwrap();
        let mut line = String::new();
        reply.read_line(&mut line).unwrap();
        assert!(line.starts_with("ok"));
        if audit_click {
            eprintln!("roundtrip {s}");
        }
    };
    say("move 400 540 1920 1200");
    if app == "shell" {
        let conf = xdg.join("config/pipewire/pipewire.conf.d");
        fs::create_dir_all(&conf).unwrap();
        fs::write(conf.join("sink.conf"),"context.objects = [ { factory = adapter args = { factory.name = support.null-audio-sink node.name = Walk media.class = Audio/Sink audio.position = [ FL FR ] } } ]").unwrap();
        group.start(&mut cmd("pipewire"), &base.join("pw"));
        wait(|| dir.join("pipewire-0").exists());
        let policy = xdg.join("config/wireplumber/main.lua.d");
        fs::create_dir_all(&policy).unwrap();
        fs::write(
            policy.join("89-private.lua"),
            "alsa_monitor.enabled = false\nv4l2_monitor.enabled = false\nlibcamera_monitor.enabled = false\n",
        )
        .unwrap();
        // Bluetooth tries to load logind, unavailable in the private seat. Only the null sink belongs here.
        let bluetooth = xdg.join("config/wireplumber/bluetooth.lua.d");
        fs::create_dir_all(&bluetooth).unwrap();
        fs::write(
            bluetooth.join("89-private.lua"),
            "bluez_monitor.enabled = false\nbluez_midi_monitor.enabled = false\n",
        )
        .unwrap();
        group.start(&mut cmd("wireplumber"), &base.join("wp"));
    }
    if app == "calendar" {
        assert!(
            cmd(&format!("{walk}/bin/dcal"))
                .args(["account", "add", "local"])
                .arg(home.join("cal"))
                .args(["--name", "walk"])
                .status()
                .unwrap()
                .success()
        )
    }
    group.start(
        cmd(&format!("{walk}/bin/{daemon}")).arg(if app == "shell" { "debug-srv" } else { "daemon" }),
        &base.join("daemon"),
    );
    wait(|| !socket(&dir, prefix).is_empty());
    pause(500);
    for name in ["bus", "system-bus"] {
        group.start(
            cmd("stdbuf").args(["-oL", "dbus-monitor", "--address", &format!("unix:path={run}/{name}")]),
            &base.join(name),
        );
    }
    pause(100);
    let log = base.join("client");
    let trace = base.join("trace");
    let steps = if scenario == "clicks" { "timepair" } else { scenario };
    let plan = fs::read_to_string(format!("wire/{steps}")).unwrap();
    let timed = plan.lines().any(|l| l.ends_with(" wait 120000"));
    if timed {
        fs::write(base.join("timed"), []).unwrap();
    }
    if let Ok(seconds) = env::var("WALK_SECONDS") {
        assert_eq!(app, "shell");
        let seconds = seconds.parse::<bool>().unwrap();
        fs::create_dir_all(xdg.join("config/dms")).unwrap();
        let media = if env::var_os("WALK_NO_LYRICS").is_some() {
            r#","dashOptions":{"media":{"lyrics":false}},"mediaLyricsProviders":[]"#
        } else {
            ""
        };
        fs::write(xdg.join("config/dms/settings.json"), format!(r#"{{"showSeconds":{seconds}{media}}}"#)).unwrap();
    }
    if matches!(scenario, "bareclock" | "secondclock" | "traffic" | "music" | "visual") {
        assert_eq!(app, "shell");
        let seconds = scenario == "secondclock";
        let visual = scenario == "visual";
        let metrics = if scenario == "traffic" {
            r#"{"id":"sysmon","enabled":true,"metrics":[{"device":"net","vals":["down","up"],"graph":true,"on":true}]},"#
        } else {
            ""
        };
        fs::create_dir_all(xdg.join("config/dms")).unwrap();
        let settings = r#"{"showSeconds":SECONDS,"audioVisualizerEnabled":VISUAL,"barConfigs":[{"id":"default","name":"Main Bar","enabled":true,"position":0,"screenPreferences":["all"],"showOnLastDisplay":true,"leftWidgets":["launcherButton","workspaceSwitcher","focusedWindow"],"centerWidgets":["music","clock","weather"],"rightWidgets":["systemTray","clipboard",METRICS"notificationButton","battery","controlCenterButton"]}]}"#
        .replace("SECONDS",&seconds.to_string()).replace("VISUAL",&visual.to_string()).replace("METRICS",metrics);
        fs::write(xdg.join("config/dms/settings.json"), settings).unwrap();
    }
    let password = plan.lines().any(|l| l.starts_with("password "));
    let pam = xdg.join("state/dms/pam");
    let script = fs::canonicalize("../../crates/dux-services/tests/fixtures/pam-password.sh").unwrap();
    let rule = format!("auth required pam_exec.so quiet expose_authtok {}\n", script.display());
    if password {
        assert_eq!(app, "shell");
        assert!(env::var_os("TRACE").is_some());
        assert!(!Path::new("/etc/pam.d/dankshell").exists());
        assert_eq!(fs::read_to_string(format!("{walk}/src/shell/assets/pam/login")).unwrap(), rule);
        // The resolver would copy the host's authentication stack over the private file.
        std::os::unix::fs::symlink("/bin/false", dir.join("dms")).unwrap();
        fs::create_dir_all(&pam).unwrap();
        for file in ["dankshell", "other"] {
            fs::write(pam.join(file), &rule).unwrap()
        }
        fs::write(xdg.join("config/dms/settings.json"), format!(r#"{{"lockPamPath":"{}/dankshell"}}"#, pam.display()))
            .unwrap();
    }
    let mut c = cmd(&format!("{walk}/bin/{side}"));
    if env::var_os("TRACE").is_some() {
        c = cmd("strace");
        if env::var_os("WAKE_TRACE").is_some() {
            c.args(["-T", "-yy", "-s", "256", "-e", "trace=%desc,%network,clone,clone3,prctl,futex"])
                .env("DUX_TRACE_TIMERS", "1");
        } else {
            c.args(["-y", "-s", "128"]);
        }
        c.args(["-f", "-qq", "-ttt", "--kill-on-exit", "-o"]).arg(&trace).arg(format!("{walk}/bin/{side}"));
    }
    if scenario == "visual" {
        let tools = dir.join("tools");
        fs::create_dir(&tools).unwrap();
        std::os::unix::fs::symlink(format!("{walk}/bin/bands"), tools.join("cava")).unwrap();
        c.env("PATH", format!("{}:{}", tools.display(), vars["PATH"]));
    }
    if password {
        c.env("PATH", format!("{run}:{}", vars["PATH"]));
    }
    for k in ["DANKCAL_SOCKET", "DFILES_SOCKET", "DMS_SOCKET"] {
        c.env(k, socket(&dir, prefix));
    }
    let now = Instant::now();
    let pid = group.start(
        c.env("LD_LIBRARY_PATH", format!("{walk}/lib-{side}"))
            .env("WAYLAND_DEBUG", "client")
            .env("DUX_COUNT_FRAMES", "1")
            .args(["-p", &config]),
        &log,
    );
    let mut marks = fs::File::create(base.join("marks")).unwrap();
    let size = |name: &str| base.join(name).metadata().map_or(0, |m| m.len());
    let mut mark = |name: &str| {
        if !trace.exists() {
            // Process totals include threads which exit between two samples.
            let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
            let fields: Vec<_> = stat.rsplit_once(") ").unwrap().1.split_whitespace().collect();
            let ticks = format!("{} {}\n", fields[11], fields[12]);
            fs::write(base.join(format!("cpu-{}", size("marks"))), ticks).unwrap();
            let mut runtime = String::new();
            let mut rows = String::new();
            for task in fs::read_dir(format!("/proc/{pid}/task")).unwrap().flatten() {
                if let Ok(status) = fs::read_to_string(task.path().join("status"))
                    && let Some(s) = status.lines().find(|s| s.starts_with("voluntary_ctxt_switches:"))
                {
                    if let Ok(stat) = fs::read_to_string(task.path().join("schedstat")) {
                        runtime.push_str(&format!("{} {}", task.file_name().to_string_lossy(), stat));
                    }
                    rows.push_str(&format!(
                        "{} {} {}\n",
                        task.file_name().to_string_lossy(),
                        s.split_whitespace().last().unwrap(),
                        status
                            .lines()
                            .find_map(|line| line.strip_prefix("Name:"))
                            .unwrap_or("")
                            .trim()
                            .replace(char::is_whitespace, "_")
                    ));
                }
            }
            if name == "first" {
                fs::write(base.join("sched-first"), rows).unwrap();
                return;
            }
            fs::write(base.join(format!("runtime-{}", size("marks"))), runtime).unwrap();
            fs::write(base.join(format!("sched-{}", size("marks"))), rows).unwrap();
        }
        writeln!(
            marks,
            "{name} {} {} {} {} {}",
            now.elapsed().as_millis(),
            size("client"),
            size("trace"),
            size("bus"),
            size("system-bus")
        )
        .unwrap();
        eprintln!("{label} {side} {name} {:?}", now.elapsed());
    };
    let settle = |start: bool, from: u64, need_frame: bool| {
        let mut last = Instant::now();
        let begin = last;
        let mut pos = 0;
        let mut seen = false;
        let mut f = fs::File::open(&log).unwrap();
        use std::io::Seek;
        f.seek(std::io::SeekFrom::Start(from)).unwrap();
        loop {
            use std::io::Read;
            let mut bytes = Vec::new();
            f.read_to_end(&mut bytes).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            if text.contains(".attach(wl_buffer") {
                last = Instant::now();
                seen = true;
            }
            pos += bytes.len();
            if (seen || !need_frame) && last.elapsed() >= Duration::from_millis(if start { 950 } else { 410 }) {
                break;
            }
            assert!(begin.elapsed().as_secs() < 45, "no quiet boundary ({pos} bytes), pid {pid}");
            pause(30);
        }
    };
    let mut prev = Vec::new();
    let mut shot = |name: &str| {
        let out = cmd(&format!("{sway}/bin/grim"))
            .env("LD_LIBRARY_PATH", &libs)
            .env("LD_PRELOAD", format!("{walk}/bin/libwalkfixture.so"))
            .args(["-t", "ppm", "-"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let bytes = out.stdout;
        let image = bytes.splitn(4, |b| *b == 10).nth(3).unwrap();
        let changed = if prev.len() == image.len() {
            prev.as_chunks::<3>().0.iter().zip(image.as_chunks::<3>().0).filter(|(a, b)| a != b).count()
        } else {
            image.len() / 3
        };
        prev = image.to_vec();
        fs::write(base.join(format!("{name}.pixels")), changed.to_string()).unwrap();
        if env::var_os("SHOTS").is_some() {
            fs::write(base.join(format!("{name}.ppm")), bytes).unwrap();
        }
    };
    // Snapshot when the first non-null attachment commits. Startup still covers this interval.
    if env::var_os("TRACE").is_none() {
        let mut reader = BufReader::new(fs::File::open(&log).unwrap());
        let mut line = Vec::new();
        let mut pending = std::collections::BTreeSet::new();
        loop {
            if reader.read_until(b'\n', &mut line).unwrap() == 0 {
                assert!(now.elapsed() < Duration::from_secs(60), "no first frame");
                pause(1);
                continue;
            }
            if !line.ends_with(b"\n") {
                continue;
            }
            if let Some((id, request)) = context::log(&String::from_utf8_lossy(&line))
                .split_once(" -> wl_surface@")
                .and_then(|(_, s)| s.split_once('.'))
            {
                if request.starts_with("attach(wl_buffer") {
                    pending.insert(id.to_owned());
                } else if request.starts_with("attach(") {
                    pending.remove(id);
                } else if request.starts_with("commit(") && pending.contains(id) {
                    mark("first");
                    break;
                }
            }
            line.clear();
        }
    }
    if app == "shell" {
        wait(|| {
            let text = context::log(&String::from_utf8_lossy(&fs::read(&log).unwrap()));
            text.lines()
                .find(|line| line.contains(".get_layer_surface(") && line.contains("\"dms:dock\""))
                .and_then(|line| line.split_once(", wl_surface@"))
                .and_then(|(_, tail)| tail.split_once(','))
                .is_some_and(|(id, _)| text.contains(&format!("wl_surface@{id}.attach(wl_buffer")))
        });
    }
    settle(true, 0, true);
    mark("start");
    shot("start");
    let ipc = |s: &str| {
        let o = cmd(&format!("{walk}/bin/qt"))
            .env("LD_LIBRARY_PATH", format!("{walk}/lib-qt"))
            .args(["ipc", "--any-display", "--newest", "-p", &config, "call"])
            .args(s.split_whitespace())
            .output()
            .unwrap();
        eprintln!("{s}: {} {}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        assert!(o.status.success(), "IPC failed: {s}");
        assert!(!String::from_utf8_lossy(&o.stdout).contains("No audio sink available"), "volume without sink");
    };
    let swaymsg = |s: &str| {
        let status = cmd(&format!("{sway}/bin/swaymsg")).env("LD_LIBRARY_PATH", &libs).arg(s).status().unwrap();
        assert!(status.success(), "swaymsg {s}");
    };
    let reps = env::var("REPEAT").map_or(1, |s| s.parse().unwrap());
    for cycle in 0..reps {
        for line in plan.lines() {
            let (name, actions) = line.split_once(' ').unwrap();
            if name == "password" {
                assert!(fs::read_to_string(&log).unwrap().contains(".locked()"));
                assert_eq!(fs::read_to_string(pam.join("dankshell")).unwrap(), rule);
            }
            mark("_");
            let from = size("client");
            for a in actions.split(';') {
                if let Some(path) = a.strip_prefix("sweep ") {
                    let [x, y, dx, dy]: [i32; 4] =
                        path.split_whitespace().map(|n| n.parse().unwrap()).collect::<Vec<_>>().try_into().unwrap();
                    for i in 1..=60 {
                        say(&format!("move {} {} 1920 1200", x + dx * i / 60, y + dy * i / 60));
                        pause(25);
                    }
                } else if a == "resize-stream" {
                    for i in 1..=60 {
                        let size = format!("resize set width {} px height {} px", 900 + i * 4, 600 + i * 2);
                        swaymsg(&size);
                        pause(25);
                    }
                } else if a == "type-stream" {
                    for code in [20, 18, 31, 20, 23, 49, 34, 14, 14, 14, 14, 14, 14, 14] {
                        say(&format!("down {code} 0"));
                        pause(60);
                        say(&format!("up {code} 0"));
                        pause(65);
                    }
                } else if let Some(s) = a.strip_prefix("ipc ") {
                    ipc(s)
                } else if let Some(s) = a.strip_prefix("sway ") {
                    swaymsg(s)
                } else if let Some(s) = a.strip_prefix("key ") {
                    say(&format!("down {s} 0"));
                    say(&format!("up {s} 0"))
                } else if let Some(s) = a.strip_prefix("wait ") {
                    pause(s.parse().unwrap())
                } else if matches!(a, "cover" | "video") {
                    let output = base.join("screen");
                    group.start(cmd(&format!("{walk}/bin/walkscreen")).arg(a), &output);
                    wait(|| fs::read_to_string(&output).is_ok_and(|s| s.contains("mapped")));
                } else if a == "player" {
                    group.start(&mut cmd(&format!("{walk}/bin/player")), &base.join("player"));
                    pause(500)
                } else if a == "tick" {
                    fs::write(home.join("tick"), "1").unwrap();
                } else if a == "cache-quiet" {
                    let cache = xdg.join("cache/quickshell/units");
                    let mut stamp = None;
                    let mut changed = Instant::now();
                    wait(|| {
                        let next = cache.metadata().and_then(|m| m.modified()).ok();
                        if next != stamp {
                            stamp = next;
                            changed = Instant::now()
                        }
                        changed.elapsed() > Duration::from_secs(3)
                    });
                } else if a == "notify" {
                    assert!(cmd("notify-send").args(["-t", "20000", "Wire", "Walk"]).status().unwrap().success())
                } else if let Some(s) = a.strip_prefix("touch ") {
                    let (tx, rx) = finger.as_mut().unwrap();
                    writeln!(tx, "{s}").unwrap();
                    let mut line = String::new();
                    rx.read_line(&mut line).unwrap();
                    assert!(line.starts_with("ok"));
                } else {
                    say(a)
                }
            }
            if name == "lock" && password {
                wait(|| {
                    fs::read_to_string(&log).unwrap().rsplit_once(".locked()").is_some_and(|(_, tail)| {
                        tail.lines().any(|l| l.contains(" wl_keyboard") && l.contains(".enter("))
                    })
                });
            }
            if name == "password" {
                wait(|| fs::read_to_string(&log).unwrap().contains(".unlock_and_destroy()"));
            }
            if timed && actions.contains("sway ") {
                let query = if actions.contains("output") { "get_outputs" } else { "get_tree" };
                let state = cmd(&format!("{sway}/bin/swaymsg"))
                    .env("LD_LIBRARY_PATH", &libs)
                    .args(["-r", "-t", query])
                    .output()
                    .unwrap();
                assert!(state.status.success());
                fs::write(base.join(format!("{name}.json")), state.stdout).unwrap();
            }
            if !timed && !actions.starts_with("wait ") && actions != "cache-quiet" {
                if name == "volume" {
                    pause(1500)
                }
                settle(
                    false,
                    from,
                    matches!(name, "wheel" | "launcher-open" | "control-open" | "notice" | "dismiss" | "theme")
                        || (name == "context-open" && !audit_click),
                )
            }
            if name == "context-open" {
                let bytes = fs::read(&log).unwrap();
                let step = context::log(&String::from_utf8_lossy(&bytes[from as usize..]));
                match context::elapsed(&step) {
                    Ok(us) => eprintln!("{label} {cycle} right release to editor attach {us} us"),
                    Err(why) if audit_click => eprintln!("{label} {cycle} incomplete {why}"),
                    Err(why) => panic!("{label}: {why}"),
                }
            }
            let label = if reps == 1 { name.to_string() } else { format!("{cycle}-{name}") };
            mark(&label);
            if !timed {
                shot(&label);
            }
            if name == "password" {
                let audit = fs::read_to_string(&trace).unwrap();
                assert!(audit.contains(&format!("execve(\"{}", script.display())) && !audit.contains("pam_unix.so"));
                assert!(fs::read_to_string(&log).unwrap().contains(".unlock_and_destroy()"));
            }
        }
    }
    let app_pid = if trace.exists() {
        fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .to_string()
    } else {
        pid.to_string()
    };
    for name in ["bus", "system-bus"] {
        let out = cmd("busctl")
            .args(["--no-pager", "--no-legend", &format!("--address=unix:path={run}/{name}"), "list"])
            .output()
            .unwrap();
        assert!(out.status.success(), "bus list failed");
        let ids = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|s| {
                let mut fields = s.split_whitespace();
                let id = fields.next()?;
                (fields.next()? == app_pid).then_some(id.to_owned())
            })
            .collect::<Vec<_>>();
        fs::write(base.join(format!("{name}.ids")), ids.join(" ")).unwrap();
    }
}
