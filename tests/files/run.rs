//! Standalone Linux driver. Build with rustc --edition=2024.
use std::os::unix::fs::{PermissionsExt, symlink};
use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

fn fixture(home: &Path) {
    fs::create_dir(home).unwrap();
    for d in ["Large", "Nested/Sub", "Source", "Target"] {
        fs::create_dir_all(home.join(d)).unwrap();
    }
    for i in 0..10_000 {
        fs::write(home.join(format!("Large/file-{i:05}.txt")), format!("test {i:05}\n")).unwrap();
    }
    for name in ["rename", "copy", "move", "drag", "trash", "conflict"] {
        fs::write(home.join(format!("Source/{name}.txt")), name).unwrap();
    }
    for (name, data) in [
        ("notes.txt", "hello, π, café\nline 2\n"),
        ("Nested/Sub/note.txt", "note"),
        ("Target/conflict.txt", "old"),
        (".hidden", "hidden"),
        ("unreadable", "private"),
    ] {
        fs::write(home.join(name), data).unwrap();
    }
    fs::write(home.join(format!("{:0200} 雪.txt", 42)), "").unwrap();
    fs::set_permissions(home.join("unreadable"), fs::Permissions::from_mode(0)).unwrap();
    for (name, target) in [("linkdir", "Nested"), ("link.txt", "notes.txt"), ("broken", "Missing")] {
        symlink(target, home.join(name)).unwrap();
    }
    let run = |program: &str, args: &[&str]| {
        assert!(Command::new(program).args(args).current_dir(home).status().unwrap().success())
    };
    run(
        "convert",
        &[
            "-size",
            "360x240",
            "gradient:orange-blue",
            "-fill",
            "yellow",
            "-draw",
            "circle 160,100 200,90",
            "sunrise.png",
        ],
    );
    run("convert", &["sunrise.png", "-rotate", "90", "portrait.jpg"]);
    run(
        "gs",
        &[
            "-q",
            "-dBATCH",
            "-dNOPAUSE",
            "-sDEVICE=pdfwrite",
            "-sOutputFile=page.pdf",
            "-c",
            "/Helvetica findfont 24 scalefont setfont 40 740 moveto (Preview sample) show showpage",
        ],
    );
    run("zip", &["-q", "bundle.zip", "notes.txt", "sunrise.png"]);
}

fn prepare(dir: &Path, source: &Path, mode: &str) {
    let standalone = mode != "prepare";
    fs::create_dir(dir).unwrap();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    if standalone {
        fs::create_dir(dir.join("home")).unwrap();
    } else {
        fixture(&dir.join("home"));
    }
    let probe = dir.join("probe");
    assert!(Command::new("cp").args(["-RL"]).arg(source).arg(&probe).status().unwrap().success());
    let shell = probe.join("shell.qml");
    if standalone {
        if mode != "prepare-rows" {
            let source = include_str!("scroll.qml");
            let qml = if mode == "prepare-grid" {
                source
                    .replace("FileListView {", "FileGridView {")
                    .replace("            columnIds: [\"size\", \"modified\"]\n", "")
            } else {
                source.to_owned()
            };
            fs::write(shell, qml).unwrap();
            fs::write(dir.join(".scroll-fixture"), "1").unwrap();
            return;
        }
        fs::write(shell, include_str!("delegates.qml")).unwrap();
        fs::write(dir.join(".rows-fixture"), "1").unwrap();
        return;
    }
    let qml = fs::read_to_string(&shell).unwrap();
    fs::write(shell, format!("{}\n{}\n}}\n", qml.trim_end().strip_suffix('}').unwrap(), include_str!("drive.qml")))
        .unwrap();
    let pane = probe.join("DCommon/FileBrowser/FilePreviewPane.qml");
    let qml = fs::read_to_string(&pane).unwrap();
    assert!(qml.contains("id: pane"));
    fs::write(
        pane,
        qml.replacen(
            "id: pane",
            r#"id: pane
    onCurrentChanged: if (current) console.warn("PREVIEW", Date.now(), entry?.name, settledViewer)"#,
            1,
        ),
    )
    .unwrap();
    let instrument = |path: &str, find: &str, code: &str| {
        let file = probe.join(path);
        let src = fs::read_to_string(&file).unwrap();
        let src = if src.contains("import Quickshell\n") {
            src
        } else {
            src.replacen("import QtQuick\n", "import QtQuick\nimport Quickshell\n", 1)
        };
        assert!(src.contains(find), "missing probe point {find} in {path}");
        fs::write(file, src.replacen(find, code, 1)).unwrap();
    };
    if env::var("FILES_LIFETIMES").as_deref() == Ok("1") {
        instrument(
            "DCommon/FileBrowser/FileListView.qml",
            "delegate: FileRow {",
            r#"property int born: 0
    property int gone: 0
    delegate: FileRow {
        Component.onCompleted: list.born++
        Component.onDestruction: list.gone++"#,
        );
        instrument(
            "shell.qml",
            "if (label===\"scroll\" && frame<120) {",
            r#"if (label==="scroll" && frame%10===0) console.warn("LIFETIME", frame, v.born, v.gone, v.height, v.cacheBuffer)
                if (label==="scroll" && frame<120) {"#,
        );
    }
    instrument(
        "DCommon/FileBrowser/DirectoryModel.qml",
        "id: root",
        r#"id: root
    onListed: {
        if (Quickshell.env("FILES_SUITE")==="trace" && path===Quickshell.env("FILES_HOME")+"/Large") {
            console.warn("PAGE",Date.now(),count,total)
            if (hasMore && count<total) loadMore()
        }
    }"#,
    );
    instrument(
        "Services/DuxFilesService.qml",
        "response = JSON.parse(line);",
        r#"const traceLine = line.length > 50000 && Quickshell.env("FILES_SUITE")==="trace";
                    const startLine = traceLine ? Date.now() : 0;
                    response = JSON.parse(line);
                    if (traceLine) console.warn("PARSE",startLine,Date.now(),line.length);"#,
    );
    for (file, method) in [("Drawer", "resolve"), ("Pane", "adoptEntries"), ("Pane", "settleNow")] {
        let call = format!("function {method}() {{");
        instrument(
            &format!("DCommon/FileBrowser/FilePreview{file}.qml"),
            &call,
            &format!(
                r#"{call}
        if (Quickshell.env("FILES_SUITE")==="trace") console.warn("STAGE",Date.now(),"{method}");"#
            ),
        );
    }
    fs::write(dir.join(".files-fixture"), "1").unwrap();
}

// Sample the UI child and Go parent separately. stat fields 14 and 15 are user and kernel ticks.
fn sample(exe: &Path, run: u32) -> String {
    // Another benchmark can use the very same executable and a different HOME.
    let belongs = |mut parent: u32| {
        while parent > 1 {
            if parent == run {
                return true;
            }
            let Ok(status) = fs::read_to_string(format!("/proc/{parent}/status")) else { return false };
            parent = status.lines().find_map(|s| s.strip_prefix("PPid:")?.trim().parse().ok()).unwrap_or(0);
        }
        false
    };
    let mut rows = vec![];
    for entry in fs::read_dir("/proc").unwrap().flatten() {
        let p = entry.path();
        if fs::read_link(p.join("exe")).as_deref().ok() != Some(exe) {
            continue;
        }
        let Ok(stat) = fs::read_to_string(p.join("stat")) else { continue };
        let f: Vec<_> = stat.split_whitespace().collect();
        if !belongs(f[3].parse().unwrap()) {
            continue;
        }
        let ticks = f[13].parse::<u64>().unwrap() + f[14].parse::<u64>().unwrap();
        let status = fs::read_to_string(p.join("status")).unwrap_or_default();
        let kb = |prefix: &str| {
            status.lines().find(|s| s.starts_with(prefix)).and_then(|s| s.split_whitespace().nth(1)).unwrap_or("?")
        };
        let mut ui = 0;
        let mut workers = 0;
        let Ok(tasks) = fs::read_dir(p.join("task")) else { continue };
        for task in tasks.flatten() {
            let Ok(data) = fs::read_to_string(task.path().join("stat")) else { continue };
            let Some((who, rest)) = data.rsplit_once(')') else { continue };
            let cpu: u64 = rest.split_whitespace().skip(11).take(2).filter_map(|n| n.parse::<u64>().ok()).sum();
            if task.file_name() == entry.file_name() {
                ui = cpu
            }
            if who.contains("(llvmpipe-") {
                workers += cpu
            }
        }
        rows.push(format!(
            "pid={} ppid={} ticks={ticks} main={ui} llvmpipe={workers} rss={} peak={}",
            f[0],
            f[3],
            kb("VmRSS:"),
            kb("VmHWM:")
        ));
    }
    rows.sort();
    rows.join(" / ")
}

// Only drive a dedicated nested Weston under a private Xvfb display.
fn input(step: &str) {
    let action = match step {
        "key-down" => "key Down",
        "key-end" => "key End",
        "key-home" => "key Home",
        "new-tab" => "key ctrl+t",
        "close-tab" => "key ctrl+w",
        "key-search" => "key ctrl+f",
        "escape" => "key Escape",
        // Drag notes.txt up the file list onto Target.
        "drop" => {
            "mousemove 320 520 sleep 0.15 mousedown 1 sleep 0.12 mousemove 320 495 sleep 0.25 mousemove 320 430 sleep 0.12 mousemove 320 335 sleep 0.16 mousemove 320 330 sleep 0.2 mouseup 1"
        }
        _ => return,
    };
    let focus = Command::new("xdotool").args(["getwindowfocus", "getwindowname"]).output().unwrap();
    assert!(focus.status.success() && focus.stdout.starts_with(b"Weston Compositor"));
    assert!(Command::new("xdotool").args(action.split_whitespace()).status().unwrap().success());
}

fn main() {
    let a: Vec<_> = env::args().collect();
    assert!(a.len() == 4, "run prepare[-rows|-list|-grid] DEST QUICKSHELL_DIR | run SUITE DEST DFILES");
    let dir = PathBuf::from(&a[2]);
    let source = fs::canonicalize(&a[3]).unwrap();
    if matches!(a[1].as_str(), "prepare" | "prepare-rows" | "prepare-list" | "prepare-grid") {
        return prepare(&dir, &source, &a[1]);
    }
    let dir = fs::canonicalize(dir).unwrap();
    let rows = a[1] == "rows";
    let scroll = a[1] == "scroll";
    let suite = &a[1];
    let marker = match suite.as_str() {
        "scroll" => ".scroll-fixture",
        "rows" => ".rows-fixture",
        _ => ".files-fixture",
    };
    assert!(dir.join(marker).is_file());
    let end = match suite.as_str() {
        "rows" => "",
        "browse" => "properties",
        "speed" | "scroll" => "scroll",
        "trace" => "large",
        "input" => "drop",
        "menu" => "menu",
        "jobs" => "target",
        _ => panic!("unknown suite"),
    };
    let home = dir.join("home");
    let log = dir.join(format!("{suite}.log"));
    let output = fs::File::create(&log).unwrap();
    let mut cmd = Command::new("timeout");
    cmd.args(["-k", "3", "90"]);
    if rows {
        let n = env::var("ROWS").unwrap_or_else(|_| "500".into()).parse::<u32>().unwrap();
        assert!(n > 0);
        cmd.env("ROWS", n.to_string());
    }
    if rows || scroll {
        cmd.env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env("QT_QPA_PLATFORM", env::var("QT_QPA_PLATFORM").unwrap_or_else(|_| "offscreen".into()));
        cmd.args(["dbus-run-session", "--"]).arg(&source).args(["qs", "-p"]).arg(dir.join("probe"));
    } else {
        cmd.args(["xvfb-run", "-a", "dbus-run-session", "--"]).arg(&source).arg("run");
    }
    cmd.current_dir(&home)
        .stdout(output.try_clone().unwrap())
        .stderr(output)
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .env("HOME", &home)
        .env("FILES_HOME", &home)
        .env("FILES_SUITE", suite)
        .env("FILES_SHOTS", &dir)
        .env("DFILES_SHELL_DIR", dir.join("probe"))
        .env("QT_QUICK_CONTROLS_STYLE", "Fusion")
        .env("GOMAXPROCS", "4")
        .env("RAYON_NUM_THREADS", "4");
    for (key, d) in [
        ("RUNTIME_DIR", "run"),
        ("DATA_HOME", "data"),
        ("CONFIG_HOME", "conf"),
        ("CACHE_HOME", "cache"),
        ("STATE_HOME", "state"),
    ] {
        let path = dir.join(d);
        fs::create_dir_all(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        cmd.env(format!("XDG_{key}"), path);
    }
    let mut reader = BufReader::new(fs::File::open(log).unwrap());
    let start = Instant::now();
    let mut child = cmd.spawn().unwrap();
    let mut done = false;
    let mut failed = false;
    let mut line = String::new();
    loop {
        if reader.read_line(&mut line).unwrap() == 0 {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success() && done && !failed, "check {suite}.log");
                break;
            }
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        if !line.ends_with('\n') {
            continue;
        }
        if rows && line.contains("ROWS_") {
            println!("{} {}", line.trim_end(), sample(&source, child.id()));
            done |= line.contains("ROWS_END 1 ");
            failed |= line.contains("ROWS_FAILED");
        } else if let Some((_, msg)) = line.trim_end().split_once("qml: ") {
            if msg.starts_with(&format!("FILES {end} ")) {
                done = true
            }
            if msg.contains("FAILED") || msg.contains("NO CONFLICT") {
                failed = true
            }
            if suite == "input"
                && let Some(s) = msg.strip_prefix("BEGIN ")
            {
                input(s.split_whitespace().next().unwrap());
            }
            if let Some(stage) = msg.strip_prefix("FILES ").and_then(|s| s.split_whitespace().next())
                && let Ok(window) = env::var("FILES_WESTON_ID")
            {
                let focus = Command::new("xdotool").args(["getwindowname", &window]).output().unwrap();
                assert!(focus.status.success() && focus.stdout.starts_with(b"Weston Compositor"));
                assert!(
                    Command::new("import")
                        .args(["-window", &window])
                        .arg(dir.join(format!("{suite}-{stage}-window.png")))
                        .status()
                        .unwrap()
                        .success()
                );
            }
            let ms = start.elapsed().as_millis();
            let stats = if msg.starts_with("BEGIN home ")
                || msg.starts_with("BEGIN scroll ")
                || msg.starts_with("FILES scroll ")
                || (suite == "trace"
                    && (msg.starts_with("BEGIN large ") || (msg.starts_with("PAGE ") && msg.ends_with(" 10000 10000"))))
            {
                sample(&source, child.id())
            } else {
                String::new()
            };
            println!("{ms} {msg} {stats}");
        }
        line.clear();
    }
    if suite == "jobs" {
        for (path, value) in [
            ("Source/renamed.txt", "rename"),
            ("Target/copy.txt", "copy"),
            ("Target/move.txt", "move"),
            ("Target/drag.txt", "drag"),
            ("Target/conflict.txt", "old"),
            ("Target/conflict (copy).txt", "conflict"),
        ] {
            assert_eq!(fs::read_to_string(home.join(path)).unwrap(), value);
        }
        for path in ["Source/trash.txt", "Source/rename.txt", "Source/move.txt"] {
            assert!(!home.join(path).exists())
        }
        assert_eq!(fs::read_to_string(dir.join("data/Trash/files/trash.txt")).unwrap(), "trash");
    }
}
