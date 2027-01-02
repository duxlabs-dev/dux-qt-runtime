//! The Wayland backend against a compositor of our own, which draws nothing: no window shows. It needs a Vulkan driver
//! that shares memory, or lavapipe (`VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json`).
//!
//! Each case is a process, as the compositor's address comes from the environment.
//!
//! With `DUX_WAYLAND_SERVE=name` the compositor runs alone until its input ends, for trying a program in it by hand.

#[path = "../common/listed.rs"]
mod listed;

#[cfg(not(target_os = "linux"))]
fn main() {
    if listed::listed("wayland") {
        return;
    }
    println!("skipped: Wayland is Linux's");
}

#[cfg(target_os = "linux")]
use std::collections::VecDeque;

#[cfg(target_os = "linux")]
mod access;
#[cfg(target_os = "linux")]
mod captures;
#[cfg(target_os = "linux")]
mod client;
#[cfg(target_os = "linux")]
mod clients;
#[cfg(target_os = "linux")]
mod desk;
#[cfg(target_os = "linux")]
mod desktops;
#[cfg(target_os = "linux")]
mod devices;
#[cfg(target_os = "linux")]
mod hyprland;
#[cfg(target_os = "linux")]
mod input;
#[cfg(target_os = "linux")]
mod others;
#[cfg(target_os = "linux")]
mod panels;
#[cfg(target_os = "linux")]
mod server;
#[cfg(target_os = "linux")]
mod shell;
#[cfg(target_os = "linux")]
mod shots;
#[cfg(target_os = "linux")]
mod stuck;
#[cfg(target_os = "linux")]
mod toplevels;
#[cfg(target_os = "linux")]
mod zoomed;

/// Drivers open one device after the other: with all cases at once, the last had to wait for most of their time.
#[cfg(target_os = "linux")]
const AT_ONCE: usize = 16;

/// How a case that can't run here ends.
#[cfg(target_os = "linux")]
const SKIPPED: i32 = 77;

#[cfg(target_os = "linux")]
fn skip(reason: &str) -> ! {
    println!("{reason}");
    std::process::exit(SKIPPED)
}

#[cfg(target_os = "linux")]
fn main() {
    let cases: Vec<client::Case> = [
        toplevels::CASES,
        input::CASES,
        panels::CASES,
        desktops::CASES,
        captures::CASES,
        clients::CASES,
        hyprland::CASES,
        others::CASES,
        zoomed::CASES,
        access::CASES,
        stuck::CASES,
    ]
    .concat();
    if let Ok(name) = std::env::var("DUX_WAYLAND_CASE") {
        let case = cases.iter().find(|c| c.0 == name).expect("a case");
        // A step that is only late fails by itself before this.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(30));
            // `eprintln` panics when the run that started this is gone, and the case would stay for good.
            _ = std::io::Write::write_all(&mut std::io::stderr(), b"the case hangs\n");
            std::process::exit(2);
        });
        return case.1("wayland-test");
    }
    if let Ok(name) = std::env::var("DUX_WAYLAND_SERVE") {
        let server = server::Shared::start(&name, server::Options { seat: false, ..Default::default() });
        println!("{name} is up until the input ends");
        std::thread::spawn(move || activate(&server));
        _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        return;
    }
    if listed::listed("wayland") {
        return;
    }
    let wanted = wanted();
    let chosen: Vec<_> =
        cases.iter().filter(|c| wanted.is_empty() || wanted.iter().any(|w| c.0.contains(w.as_str()))).collect();
    assert!(!chosen.is_empty(), "no case has a name with {wanted:?}");
    let dir = std::env::temp_dir().join(format!("dux-wayland-{}", std::process::id()));
    let driver = captures::Driver::ask().expect("a Vulkan driver");
    if !driver.shows_windows {
        println!(
            "skipped: the GPU's driver can't share memory with a compositor. May this user open /dev/dri/renderD*?"
        );
        return;
    }
    let modifiers = driver.modifiers.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let (mut running, mut rate) = (VecDeque::new(), None);
    let mut failed = 0;
    for &(name, _) in chosen {
        let runtime = dir.join(name);
        std::fs::create_dir_all(&runtime).expect("a directory");
        executable(&runtime.join("xdg-open"), others::OPENER);
        std::fs::write(runtime.join("Compose"), "<dead_acute> <a> : \"á\" aacute\n").expect("a compose table");
        let path = std::env::var("PATH").unwrap_or_default();
        let mut c = std::process::Command::new(std::env::current_exe().expect("a path"));
        c.env("DUX_WAYLAND_CASE", name).env("XDG_RUNTIME_DIR", &runtime).env("WAYLAND_DISPLAY", "wayland-test");
        c.env(server::MODIFIERS, &modifiers).env("XCOMPOSEFILE", runtime.join("Compose"));
        // Nothing here reaches the desktop it runs on: nobody listens there, unless the case does.
        c.env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}/bus", runtime.display()))
            .env("PATH", format!("{}:{path}", runtime.display()))
            .env_remove("XDG_ACTIVATION_TOKEN");
        match name.starts_with(zoomed::PREFIX) {
            true => c.env("QT_SCALE_FACTOR", "1.5"),
            false => c.env_remove("QT_SCALE_FACTOR"),
        };
        c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        if name == "two_windows_keep_the_full_rate" {
            rate = Some((name, c));
            continue;
        }
        if running.len() == AT_ONCE
            && let Some((name, child)) = running.pop_front()
        {
            failed += usize::from(!passes(name, child));
        }
        running.push_back((name, c.spawn().expect("a process")));
    }
    // Measure frame throughput after the other compositors and their software renderers have exited.
    let last = rate.into_iter().map(|(name, mut c)| (name, c.spawn().expect("a process")));
    for (name, child) in running.into_iter().chain(last) {
        failed += usize::from(!passes(name, child));
    }
    _ = std::fs::remove_dir_all(dir);
    assert_eq!(failed, 0, "cases failed");
}

/// Waits for the end of a case, and says how it went.
#[cfg(target_os = "linux")]
fn passes(name: &str, child: std::process::Child) -> bool {
    let out = child.wait_with_output().expect("an end");
    if out.status.code() == Some(SKIPPED) {
        println!("test {name} ... skipped: {}", String::from_utf8_lossy(&out.stdout).trim());
        return true;
    }
    // What it was given together with the refused is not drawn either.
    let refused = String::from_utf8_lossy(&out.stderr).contains("the GPU refuses");
    let passes = out.status.success() && !refused;
    println!("test {name} ... {}", if passes { "ok" } else { "FAILED" });
    if !passes {
        println!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    }
    passes
}

/// Parts of names of cases. What else there is belongs to cargo-nextest, and to tests with Rust's own `main`.
#[cfg(target_os = "linux")]
fn wanted() -> Vec<String> {
    let mut arguments = std::env::args().skip(1);
    let mut names = Vec::new();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--test-threads" | "--skip" | "--format" => _ = arguments.next(),
            "wayland" => {}
            a if a.starts_with('-') => {}
            _ => names.push(argument),
        }
    }
    names
}

#[cfg(target_os = "linux")]
fn executable(path: &std::path::Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text).expect("a file");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("its mode");
}

/// Brings each new window forward, as a desktop does.
#[cfg(target_os = "linux")]
fn activate(server: &server::Shared) -> ! {
    use wayland_protocols::xdg::shell::server::xdg_toplevel::State;
    let mut known = std::collections::BTreeSet::new();
    loop {
        let mut s = server.get();
        let shown = |s: &server::Surface| s.top.is_some() && s.frames > 0;
        let new: Vec<String> = s.surfaces.values().filter(|s| shown(s)).map(|s| s.title.clone()).collect();
        for title in new {
            if known.insert(title.clone()) {
                s.configure(&title, (0, 0), &[State::Activated]);
            }
        }
        drop(s);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
