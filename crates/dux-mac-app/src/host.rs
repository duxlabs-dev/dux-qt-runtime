//! From the start of the app to its end.

use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, ExitCode};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};
use std::{env, thread};

use notify::{RecursiveMode, Watcher};
use rune_notify::Notification;
use serde_json::Value;

use crate::app::App;
use crate::bus::Bus;
use crate::daemon::{self, Ask, Daemon};
use crate::desktop::{self, Desktop};
use crate::ffi::{self, Event, Runtime};
use crate::login;
use crate::openers;
use crate::places::{Bundle, Places};
use crate::volumes::Volumes;

const USAGE: &str = "\
Starts the app. Usually `open` does, with these after --args:

  --profile <folder>   keep everything there, away from the user's own things
  --hidden             start without the window";

#[derive(Debug, Default, PartialEq)]
struct Options {
    profile: Option<PathBuf>,
    hidden: bool,
    /// The app before is still ending.
    restarted: bool,
}

fn parse(arguments: &[String]) -> Option<Options> {
    let mut options = Options::default();
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        match &**argument {
            "--profile" => options.profile = Some(rest.next().map(PathBuf::from).filter(|p| p.is_absolute())?),
            "--hidden" => options.hidden = true,
            "--restarted" => options.restarted = true,
            _ => return None,
        }
    }
    Some(options)
}

pub fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let done = env::current_exe().and_then(|p| p.canonicalize()).map_err(|e| e.to_string()).and_then(|program| {
        let bundle = Bundle::of(&program).ok_or("This runs from inside an app bundle.")?;
        match &*arguments.iter().map(String::as_str).collect::<Vec<_>>() {
            ["--daemon"] => {
                daemon::supervise(&bundle.programs().join(bundle.app()?.daemon.program)).map_err(|e| e.to_string())
            }
            ["--openers", from, to] => {
                openers::write(Path::new(from), Path::new(to)).map(|()| ExitCode::SUCCESS).map_err(|e| e.to_string())
            }
            ["--thumbnail", size, from, to] => {
                openers::thumbnail(size, Path::new(from), Path::new(to)).map(|()| ExitCode::SUCCESS)
            }
            ["--open-uri", uri] => desktop::open_uri(uri).map(|()| ExitCode::SUCCESS),
            // As an app of its own and not a part of launchd's job, which ends with the login item.
            ["--login"] => open(&bundle, &["-g", "-j"], &["--hidden"]).map(|()| ExitCode::SUCCESS),
            _ => run(&program, &bundle, &parse(&arguments).ok_or(USAGE)?),
        }
    });
    done.unwrap_or_else(|e| {
        eprintln!("{e}");
        ExitCode::FAILURE
    })
}

fn open(bundle: &Bundle, how: &[&str], arguments: &[&str]) -> Result<(), String> {
    let mut command = Command::new("/usr/bin/open");
    command.args(how).arg(bundle.root()).arg("--args").args(arguments);
    let status = command.status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("open failed: {status}")) }
}

/// What the callbacks of the runtime, which carry nothing, reach.
struct Around {
    ask: mpsc::Sender<Ask>,
    desktop: Arc<Desktop>,
}

static AROUND: OnceLock<Around> = OnceLock::new();

fn heard(event: Event) {
    let Some(around) = AROUND.get() else { return };
    match event {
        Event::Reopen => _ = around.ask.send(Ask::Show),
        Event::Open(url) => _ = around.ask.send(Ask::Open(url)),
        Event::Dark(dark) => around.desktop.set_dark(dark),
    }
}

fn run(program: &Path, bundle: &Bundle, options: &Options) -> Result<ExitCode, String> {
    let app = bundle.app()?;
    // A bundle made for trying has its folder in the Info.plist.
    let profile = options.profile.clone().or_else(|| env::var_os("DUX_APP_PROFILE").map(PathBuf::from));
    let id = identifier(bundle)?;
    let places = match &profile {
        Some(profile) => Places::of_profile(profile),
        None => Places::of_user(&env::home_dir().ok_or("There is no home folder.")?, &env::temp_dir(), &id),
    };
    places.create(&app).map_err(|e| e.to_string())?;
    let Some(mut lock) = only_one(&places.data, options)? else { return Ok(ExitCode::SUCCESS) };
    log_to(&places.logs).map_err(|e| format!("{}: {e}", places.logs.display()))?;

    let bus_path = places.run.join(format!("{id}.bus"));
    let listener = Bus::bind(&bus_path).map_err(|e| format!("{}: {e}", bus_path.display()))?;
    if app.file_manager {
        find_openers(program, bundle, &places)?;
    }
    let mut environment = places.environment(bundle, &app);
    let mut address = OsString::from("unix:path=");
    address.push(&bus_path);
    if app.file_manager {
        // Disks are on the system's bus, which Go's D-Bus library looks for here on macOS. It is a path alone.
        environment.push(("DBUS_LAUNCHD_SESSION_BUS_SOCKET".into(), bus_path.clone().into()));
    }
    environment.push(("DBUS_SESSION_BUS_ADDRESS".into(), address));
    if let Some(settings) = &app.scale_in {
        environment.extend(scale(
            &app,
            &places.of_daemon(&app).join(settings),
            env::var_os("QT_SCALE_FACTOR").is_some(),
        ));
    }
    let mut daemon = Daemon::start(program, &environment).map_err(|e| e.to_string())?;
    let socket = places.socket(&app, daemon.id);
    let restart = app.restart_sign.as_ref().map(|sign| places.of_daemon(&app).join(sign));
    let hidden = if starts_hidden(restart.as_deref(), options) { "1" } else { "" };
    environment.push((app.variable("SOCKET"), socket.clone().into()));
    environment.push((app.variable("START_HIDDEN"), hidden.into()));
    ffi::set_environment(environment)?;

    let bus = Bus::default();
    let volumes = app.file_manager.then(|| Volumes::new(bus.clone()));
    let desktop = Desktop::new(bus.clone(), ffi::dark(), volumes.clone());
    bus.serve(listener, desktop.clone()).map_err(|e| e.to_string())?;
    if let Err(e) = lock.set_len(0).and_then(|()| lock.write_all(socket.as_os_str().as_encoded_bytes())) {
        eprintln!("Another start won't find this one: {e}");
    }

    // Takes about as long as the daemon does.
    let runtime = Runtime::load(&bundle.runtime())?;
    daemon.wait_for(&socket).map_err(|e| e.to_string())?;

    let tells = app.notifications;
    let ask = daemon::asker(socket, app.open_file.clone(), move |url, why| {
        if !tells {
            return;
        }
        let name = daemon::name_of(url);
        rune_notify::post(&Notification::new("open", format!("Couldn't open {name}")).body(why));
    });
    if let Some(method) = app.after_wake.clone() {
        let woken = ask.clone();
        ffi::on_wake(move || _ = woken.send(Ask::Refresh(method.clone())));
    }
    if let Some(volumes) = volumes {
        ffi::on_volumes(move || volumes.changed());
    }
    if app.notifications {
        desktop.listen_for_clicks();
    }
    _ = AROUND.set(Around { ask, desktop });

    let ending = Arc::new(AtomicBool::new(false));
    let input = daemon.supervisor.stdin.take();
    let again = Again { bundle: bundle.root().to_owned(), profile: options.profile.clone() };
    let login = app.login_item.then(|| Login {
        file: places.autostart(&app),
        plist: app.login_plist(),
        allowed: options.profile.is_none(),
    });
    let watching = watch(login, restart, input, again).map_err(|e| e.to_string())?;
    let (over, mut supervisor) = (ending.clone(), daemon.supervisor);
    let waiting = thread::spawn(move || {
        let status = supervisor.wait();
        _ = fs::remove_file(bus_path);
        // "Quit" asks the daemon to end, and the app follows.
        if !over.load(Ordering::Relaxed) {
            eprintln!("The daemon ended: {status:?}");
            daemon::terminate(std::process::id());
        }
    });

    let qml = bundle.qml();
    let code = runtime.run(&["qs", "-p", &qml.to_string_lossy()], heard)?;
    ending.store(true, Ordering::Relaxed);
    // Closes the supervisor's input.
    drop(watching);
    _ = waiting.join();
    Ok(ExitCode::from(u8::try_from(code).unwrap_or(1)))
}

/// `CFBundleIdentifier`, which names the folders. A bundle for trying has another one.
fn identifier(bundle: &Bundle) -> Result<String, String> {
    let plist = fs::read_to_string(bundle.root().join("Contents/Info.plist")).map_err(|e| e.to_string())?;
    let after = plist.split_once("<key>CFBundleIdentifier</key>").and_then(|(_, rest)| rest.split_once("<string>"));
    let id = after.and_then(|(_, rest)| rest.split_once("</string>")).map(|(id, _)| id.trim().to_owned());
    id.ok_or_else(|| "The Info.plist has no identifier.".into())
}

/// An app started from the Finder has nowhere to write. The log of the run before stays.
fn log_to(folder: &Path) -> io::Result<()> {
    if io::stderr().is_terminal() {
        return Ok(());
    }
    let path = folder.join("app.log");
    _ = fs::rename(&path, folder.join("app.old.log"));
    rustix::stdio::dup2_stderr(File::create(path)?)?;
    Ok(())
}

/// `None` if another one with the same data runs, which then shows itself.
fn only_one(data: &Path, options: &Options) -> Result<Option<File>, String> {
    let path = data.join("running");
    let file = File::options().read(true).write(true).create(true).truncate(false).open(&path);
    let mut file = file.map_err(|e| format!("{}: {e}", path.display()))?;
    let end = Instant::now() + Duration::from_secs(if options.restarted { 10 } else { 0 });
    while let Err(refused) = file.try_lock() {
        if let TryLockError::Error(e) = refused {
            return Err(format!("{}: {e}", path.display()));
        }
        if Instant::now() < end {
            thread::sleep(Duration::from_millis(20));
            continue;
        }
        let mut socket = String::new();
        _ = file.read_to_string(&mut socket);
        eprintln!("It is running already.");
        if !options.hidden {
            daemon::call(Path::new(&socket), "ui.show", &Value::Null)?;
        }
        return Ok(None);
    }
    Ok(Some(file))
}

/// Who asked for a restart was looking at the window. The sign holds for one start, whichever that is.
fn starts_hidden(restart: Option<&Path>, options: &Options) -> bool {
    let wanted = restart.is_some_and(|sign| fs::remove_file(sign).is_ok());
    options.hidden && !wanted
}

/// The zoom of the app's settings, which the daemon would hand over if it started the UI.
fn scale(app: &App, settings: &Path, set: bool) -> Vec<(String, OsString)> {
    if set {
        return Vec::new();
    }
    let json: Value = fs::read(settings).ok().and_then(|s| serde_json::from_slice(&s).ok()).unwrap_or_default();
    let scale = json["uiScale"].as_f64().filter(|s| *s > 0.).unwrap_or(1.);
    let mut all = vec![(app.variable("UI_SCALE"), scale.to_string().into())];
    if scale != 1. {
        all.push(("QT_SCALE_FACTOR".into(), scale.to_string().into()));
    }
    all
}

struct Again {
    bundle: PathBuf,
    profile: Option<PathBuf>,
}

struct Login {
    file: PathBuf,
    plist: String,
    allowed: bool,
}

/// Follows what the daemon writes for a Linux desktop: the login item, and the wish to be restarted. `input` keeps
/// the daemon alive, and goes when the result does.
fn watch(
    login: Option<Login>,
    restart: Option<PathBuf>,
    mut input: Option<ChildStdin>,
    again: Again,
) -> notify::Result<impl Drop + use<>> {
    let files = login.iter().map(|l| &l.file).chain(&restart);
    let folders: Vec<PathBuf> = files.filter_map(|p| p.parent()).map(Path::to_owned).collect();
    for folder in &folders {
        fs::create_dir_all(folder)?;
    }
    if let Some(login) = login.as_ref().filter(|l| l.allowed) {
        login::adopt(&login.plist, &login.file);
    }
    let mut restarted = false;
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        // The daemon's data is next to them, and changes often.
        let about = |file: &Path| event.paths.iter().any(|p| p.file_name() == file.file_name());
        if let Some(login) = login.as_ref().filter(|l| about(&l.file)) {
            login::follow(&login.plist, &login.file, login.allowed);
        }
        let Some(restart) = restart.as_ref().filter(|r| about(r)) else { return };
        if input.is_some() && !std::mem::replace(&mut restarted, restart.exists()) && restarted {
            // The next one waits for this one's end.
            let bundle = Bundle::at(again.bundle.clone());
            let profile = again.profile.as_ref().map(|p| p.to_string_lossy().into_owned());
            let mut arguments = vec!["--restarted"];
            arguments.extend(profile.iter().flat_map(|p| ["--profile", p]));
            match open(&bundle, &["-n"], &arguments) {
                Ok(()) => drop(input.take()),
                Err(e) => eprintln!("Restarting: {e}"),
            }
        }
    })?;
    for folder in &folders {
        watcher.watch(folder, RecursiveMode::NonRecursive)?;
    }
    Ok(watcher)
}

/// What opens which files, for the daemon to read when it starts. The next starts take what is there, and the daemon
/// notices when it is replaced.
fn find_openers(program: &Path, bundle: &Bundle, places: &Places) -> Result<(), String> {
    let mut find = Command::new(program);
    let mut find = find
        .arg("--openers")
        .arg(bundle.resources().join("share/mime/globs2"))
        .arg(&places.share)
        .spawn()
        .map_err(|e| e.to_string())?;
    if !places.share.join(openers::LIST).exists() {
        find.wait().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line() {
        let parse = |a: &[&str]| parse(&a.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>());
        assert_eq!(parse(&[]), Some(Options::default()));
        let all = Options { profile: Some("/tmp/a".into()), hidden: true, restarted: false };
        assert_eq!(parse(&["--hidden", "--profile", "/tmp/a"]), Some(all));
        for bad in [&["--profile"][..], &["--profile", "a"], &["x"]] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_restart_shows_the_window_once() {
        let dir = tempfile::tempdir().unwrap();
        let sign = dir.path().join("restart");
        let hidden = Options { hidden: true, ..Options::default() };
        for (options, start) in [(&hidden, false), (&Options::default(), false), (&hidden, true)] {
            if !start {
                fs::write(&sign, "").unwrap();
            }
            assert_eq!(starts_hidden(Some(&sign), options), start);
        }
    }

    #[test]
    fn the_zoom_as_dcal_hands_it_over() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("s.json");
        let names = |set| {
            scale(&crate::app::tests::calendar(), &file, set)
                .into_iter()
                .map(|(n, v)| format!("{n}={}", v.display()))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(false), ["DANKCAL_UI_SCALE=1"]);
        fs::write(&file, r#"{"uiScale":1.25}"#).unwrap();
        assert_eq!(names(false), ["DANKCAL_UI_SCALE=1.25", "QT_SCALE_FACTOR=1.25"]);
        assert!(names(true).is_empty());
    }

    #[test]
    fn a_second_one_with_the_same_data_gives_way() {
        let dir = tempfile::tempdir().unwrap();
        let options = Options { hidden: true, ..Options::default() };
        let first = only_one(dir.path(), &options).unwrap();
        assert!(first.is_some());
        assert!(only_one(dir.path(), &options).unwrap().is_none());
        drop(first);
        assert!(only_one(dir.path(), &options).unwrap().is_some());
    }
}
