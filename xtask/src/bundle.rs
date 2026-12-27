//! Makes the macOS app of a Dux app. docs/MACOS_APP.md says what is in it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::tools::{Result, cargo, root, step};

const OURS: &str = "libdux_qt_runtime.dylib";

/// The login item's `SMAppService` came with it.
const OLDEST: &str = "13.0";
#[derive(Debug, PartialEq)]
struct Options {
    app: PathBuf,
    profile: String,
    out: Option<PathBuf>,
    /// The bundle keeps everything in this folder and goes by a name of its own.
    trial: Option<PathBuf>,
    /// A library built elsewhere: ours, as `release --pgo` leaves it, or another to compare with.
    runtime: Option<PathBuf>,
}

fn parse(args: &[&str]) -> Result<Options> {
    let usage = "cargo xtask bundle --app <checkout> [--release | --profile <profile>] [--out <folder>] \
                 [--trial <folder>] [--runtime <library>]";
    let mut app = None;
    let mut options = Options { app: PathBuf::new(), profile: "release".into(), out: None, trial: None, runtime: None };
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if *arg == "--release" {
            options.profile = "release".into();
            continue;
        }
        let value = rest.next().filter(|v| !v.is_empty() && !v.starts_with('-')).ok_or(usage)?;
        match *arg {
            "--app" => app = Some(PathBuf::from(value)),
            "--profile" => options.profile = (*value).into(),
            "--out" => options.out = Some(value.into()),
            "--trial" => options.trial = Some(value.into()),
            "--runtime" => options.runtime = Some(value.into()),
            _ => return Err(usage.into()),
        }
    }
    options.app = app.ok_or(usage)?;
    if options.trial.as_ref().is_some_and(|t| !t.is_absolute()) {
        return Err("--trial takes an absolute path.".into());
    }
    Ok(options)
}

fn told<T>(path: &Path, result: io::Result<T>) -> Result<T> {
    result.map_err(|e| format!("{}: {e}", path.display()))
}

pub fn run(args: &[&str]) -> Result {
    let options = parse(args)?;
    if !cfg!(target_os = "macos") {
        return Err("Only macOS has what signs and draws the parts of an app.".into());
    }
    let app = told(&options.app, options.app.canonicalize())?;
    let about = App::of(&app)?;
    let qml = app.join("quickshell");
    // A checkout without its submodule.
    if !qml.join("DCommon/Widgets/DIcon.qml").is_file() {
        return Err(format!("{} lacks DCommon: git submodule update --init", app.display()));
    }

    let target = std::env::current_dir()
        .map_err(|e| e.to_string())?
        .join(std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| root().join("target").into()));
    let mut build = cargo(["build", "--profile", &options.profile, "-p", "dux-mac-app"])?;
    if options.runtime.is_none() {
        build.args(["-p", "dux-qt-runtime", "--lib", "--bins"]);
    }
    step("Runtime", build.env("MACOSX_DEPLOYMENT_TARGET", OLDEST).env("CARGO_TARGET_DIR", &target))?;
    let built = target.join(if options.profile == "dev" { "debug" } else { &options.profile });

    let out = options.out.clone().unwrap_or_else(|| target.join("bundle"));
    let out = told(&out, std::path::absolute(&out))?;
    let bundle = out.join(format!("{}{}.app", about.name, if options.trial.is_some() { " Trial" } else { "" }));
    // Made next to it, so that a failure leaves the one before.
    let new = out.join(format!(".{}.new", about.name));
    if new.exists() {
        told(&new, fs::remove_dir_all(&new))?;
    }
    let contents = new.join("Contents");
    for folder in ["MacOS", "Frameworks", "Resources"] {
        told(&contents, fs::create_dir_all(contents.join(folder)))?;
    }

    let version = version(&app);
    let daemon = contents.join("MacOS").join(&about.daemon);
    let mut go = Command::new("nice");
    go.args(["-n", "10", "go", "build", "-trimpath", "-p", &crate::tools::jobs()?.to_string(), "-o"]).arg(&daemon);
    go.arg(format!("-ldflags=-s -w -X main.Version={version}")).arg(format!("./cmd/{}", about.daemon));
    // The QML stays outside of it, where the runtime's cache can tell by the files that nothing changed.
    step("Daemon", go.current_dir(app.join("core")).env("CGO_ENABLED", "0").env("GOFLAGS", "-mod=readonly"))?;

    let program = contents.join("MacOS").join(&about.program);
    told(&program, fs::copy(built.join("dux-mac-app"), &program))?;
    let library = match &options.runtime {
        Some(ours) if ours.file_name().is_some_and(|n| n == OURS) => {
            (ours.clone(), contents.join("Frameworks").join(OURS))
        }
        Some(other) => (other.clone(), contents.join("Frameworks/libdux-qt-runtime.0.dylib")),
        None => (built.join(OURS), contents.join("Frameworks").join(OURS)),
    };
    told(&library.0, fs::copy(&library.0, &library.1))?;
    step("Strip", Command::new("strip").args(["-x", "-S"]).args([&library.1, &program]))?;
    let source = contents.join("Resources/qml");
    copy_qml(&qml, &source)?;
    if options.runtime.is_none() {
        step(
            "Compile QML",
            Command::new(built.join("dux-qt-runtime"))
                .arg("--compile")
                .arg(&source)
                .arg("-o")
                .arg(contents.join("Resources/qml-cache")),
        )?;
    }
    icon(&app.join(format!("assets/{}.svg", about.id)), &contents.join("Resources"))?;

    copy(&about.folder.join("share"), &contents.join("Resources/share"), &|_| true)?;
    let notices = contents.join("Resources/share/dux-qt-runtime");
    crate::notices::write(&notices)?;
    for name in ["LICENSE", "LICENSE-GPL"] {
        told(&notices, fs::copy(root().join(name), notices.join(name)))?;
    }
    told(&app, fs::copy(app.join("LICENSE"), notices.join("APP-LICENSE")))?;

    let write = |path: PathBuf, text: String| told(&path, fs::write(&path, text));
    write(contents.join("Resources/app.json"), about.json.to_string())?;
    if about.json["login_item"] == true {
        let folder = contents.join("Library/LaunchAgents");
        told(&folder, fs::create_dir_all(&folder))?;
        write(folder.join(format!("{}.login.plist", about.id)), login_plist(&id(&about, &options), &about.program))?;
    }
    write(contents.join("Info.plist"), info(&about, &options, &version))?;
    write(contents.join("PkgInfo"), "APPL????".into())?;

    sign(&new, &[&library.1, &daemon])?;
    if bundle.exists() {
        told(&bundle, fs::remove_dir_all(&bundle))?;
    }
    told(&bundle, fs::rename(&new, &bundle))?;
    report(&bundle, &about)
}

/// An app as its `app.json` describes it.
#[derive(Debug)]
struct App {
    /// With `app.json`, and `share` for what a Linux system has in `/usr/share`.
    folder: PathBuf,
    json: Value,
    name: String,
    id: String,
    program: String,
    daemon: String,
}

impl App {
    /// The checkout's own description in `macos`, or ours. The icon tells which app it is.
    fn of(checkout: &Path) -> Result<Self> {
        let own = checkout.join("macos");
        if own.join("app.json").is_file() {
            return Self::read(own);
        }
        let ours = root().join("xtask/apps");
        for folder in told(&ours, fs::read_dir(&ours))? {
            let app = Self::read(told(&ours, folder)?.path())?;
            if checkout.join(format!("assets/{}.svg", app.id)).is_file() {
                return Ok(app);
            }
        }
        Err(format!("No description of {}: it takes macos/app.json, as in xtask/apps.", checkout.display()))
    }

    fn read(folder: PathBuf) -> Result<Self> {
        let path = folder.join("app.json");
        let json: Value = serde_json::from_str(&told(&path, fs::read_to_string(&path))?)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let text = |value: &Value, what: &str| {
            value.as_str().map(str::to_owned).ok_or_else(|| format!("{} lacks {what}", path.display()))
        };
        Ok(Self {
            name: text(&json["name"], "name")?,
            id: text(&json["id"], "id")?,
            program: text(&json["program"], "program")?,
            daemon: text(&json["daemon"]["program"], "daemon.program")?,
            json,
            folder,
        })
    }
}

/// macOS remembers by it what the user allowed, so each trial has its own.
fn id(app: &App, options: &Options) -> String {
    let Some(trial) = &options.trial else { return app.id.clone() };
    let name =
        trial.file_name().unwrap_or_default().to_string_lossy().replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    format!("{}.trial-{name}", app.id)
}

/// Numbers with dots, all that macOS takes.
fn version(app: &Path) -> String {
    let git = Command::new("git").args(["describe", "--tags", "--abbrev=0"]).current_dir(app).output();
    let tag = git.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    let numbers = tag.unwrap_or_default().trim_start_matches('v').split('-').next().unwrap_or("").to_owned();
    let fine = !numbers.is_empty() && numbers.split('.').all(|n| n.parse::<u32>().is_ok());
    if fine { numbers } else { "0.0.0".into() }
}

/// As `sync-shell` of the apps' Makefiles: what is for developers stays out.
fn copy_qml(from: &Path, to: &Path) -> Result {
    copy(from, to, &|name| {
        !(name.starts_with('.') || matches!(name, "scripts" | "tests" | "extract_translations.py" | "i18nsync.py"))
    })
}

/// Links become what they point at.
fn copy(from: &Path, to: &Path, wanted: &dyn Fn(&str) -> bool) -> Result {
    copy_tree(from, to, wanted, &mut Vec::new())
}

fn copy_tree(from: &Path, to: &Path, wanted: &dyn Fn(&str) -> bool, ancestors: &mut Vec<PathBuf>) -> Result {
    let here = told(from, from.canonicalize())?;
    if ancestors.contains(&here) {
        return Err(format!("{} forms a directory cycle", from.display()));
    }
    ancestors.push(here);
    told(to, fs::create_dir_all(to))?;
    for entry in told(from, fs::read_dir(from))? {
        let name = told(from, entry)?.file_name();
        if !wanted(&name.to_string_lossy()) {
            continue;
        }
        let (path, to) = (from.join(&name), to.join(&name));
        // Through links.
        if told(&path, fs::metadata(&path))?.is_dir() {
            copy_tree(&path, &to, wanted, ancestors)?;
        } else {
            told(&path, fs::copy(&path, &to))?;
        }
    }
    ancestors.pop();
    Ok(())
}

/// The kinds of pictures in an .icns that are PNGs, and their sizes.
const PICTURES: [(&[u8; 4], u32); 8] = [
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic07", 128),
    (b"ic13", 256),
    (b"ic08", 256),
    (b"ic14", 512),
    (b"ic09", 512),
    (b"ic10", 1024),
];

fn icon(svg: &Path, resources: &Path) -> Result {
    let mut pictures = Vec::new();
    let png = resources.join("icon.png");
    for (kind, size) in PICTURES {
        let size = size.to_string();
        let mut sips = Command::new("sips");
        sips.args(["-s", "format", "png", "--resampleHeightWidth", &size, &size]).arg(svg).arg("--out").arg(&png);
        let output = sips.output().map_err(|e| format!("sips: {e}"))?;
        if !output.status.success() {
            return Err(format!("sips can't draw {}: {}", svg.display(), String::from_utf8_lossy(&output.stderr)));
        }
        pictures.push((kind, told(&png, fs::read(&png))?));
    }
    told(&png, fs::remove_file(&png))?;
    let path = resources.join("icon.icns");
    told(&path, fs::write(&path, icns(&pictures)))
}

fn icns(pictures: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let length = |bytes: usize| u32::try_from(bytes + 8).expect("small pictures").to_be_bytes();
    let mut body = Vec::new();
    for (kind, png) in pictures {
        body.extend_from_slice(*kind);
        body.extend_from_slice(&length(png.len()));
        body.extend_from_slice(png);
    }
    [b"icns", &length(body.len())[..], &body].concat()
}

const PLIST: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
    <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
    <plist version=\"1.0\">\n";

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn info(app: &App, options: &Options, version: &str) -> String {
    let (id, program, about) = (id(app, options), &app.program, &app.json["bundle"]);
    let name = if options.trial.is_some() { format!("{} Trial", app.name) } else { app.name.clone() };
    let text = |value: &Value| escaped(value.as_str().unwrap_or_default());
    let list = |all: &Value| -> String {
        all.as_array().into_iter().flatten().map(|one| format!("<string>{}</string>", text(one))).collect()
    };
    let mut more = String::new();
    // What opened them before does until the user says otherwise.
    if let Some(links) = about.get("links").filter(|links| !links.is_null()) {
        more += &format!(
            "  <key>CFBundleURLTypes</key>
  <array><dict>
    <key>CFBundleURLName</key><string>{}</string>
    <key>CFBundleTypeRole</key><string>Viewer</string>
    <key>LSHandlerRank</key><string>Alternate</string>
    <key>CFBundleURLSchemes</key><array>{}</array>
  </dict></array>\n",
            text(&links["name"]),
            list(&links["schemes"])
        );
    }
    let documents = &about["documents"];
    more += &format!(
        "  <key>CFBundleDocumentTypes</key>
  <array><dict>
    <key>CFBundleTypeName</key><string>{}</string>
    <key>CFBundleTypeRole</key><string>{}</string>
    <key>LSHandlerRank</key><string>Alternate</string>
    <key>LSItemContentTypes</key><array>{}</array>
  </dict></array>\n",
        text(&documents["name"]),
        text(&documents["role"]),
        list(&documents["types"])
    );
    for (key, why) in about["why"].as_object().into_iter().flatten() {
        more += &format!("  <key>{}</key><string>{}</string>\n", escaped(key), text(why));
    }
    if let Some(folder) = &options.trial {
        let folder = escaped(&folder.to_string_lossy());
        more += &format!(
            "  <key>LSEnvironment</key>\n  <dict><key>DUX_APP_PROFILE</key><string>{folder}</string></dict>\n"
        );
    }
    let category = text(&about["category"]);
    format!(
        "{PLIST}<dict>
  <key>CFBundleIdentifier</key><string>{id}</string>
  <key>CFBundleName</key><string>{name}</string>
  <key>CFBundleDisplayName</key><string>{name}</string>
  <key>CFBundleExecutable</key><string>{program}</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>{version}</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleAllowMixedLocalizations</key><true/>
  <key>LSMinimumSystemVersion</key><string>{OLDEST}</string>
  <key>LSApplicationCategoryType</key><string>{category}</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
{more}</dict>
</plist>
"
    )
}

fn login_plist(id: &str, program: &str) -> String {
    format!(
        "{PLIST}<dict>
  <key>Label</key><string>{id}.login</string>
  <key>BundleProgram</key><string>Contents/MacOS/{program}</string>
  <key>ProgramArguments</key><array><string>Contents/MacOS/{program}</string><string>--login</string></array>
  <key>RunAtLoad</key><true/>
  <key>LimitLoadToSessionType</key><string>Aqua</string>
</dict>
</plist>
"
    )
}

/// Ad hoc: it runs on this Mac, and on others once the user allows it. Inner parts come first.
fn sign(bundle: &Path, parts: &[&Path]) -> Result {
    step("Extended attributes", Command::new("xattr").arg("-cr").arg(bundle))?;
    for part in parts.iter().copied().chain([bundle]) {
        step("Sign", Command::new("codesign").args(["--force", "--sign", "-", "--timestamp=none"]).arg(part))?;
    }
    step("Check the signature", Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(bundle))
}

fn size(path: &Path) -> io::Result<u64> {
    let data = fs::symlink_metadata(path)?;
    if !data.is_dir() {
        return Ok(data.len());
    }
    fs::read_dir(path)?.map(|entry| size(&entry?.path())).sum()
}

fn report(bundle: &Path, app: &App) -> Result {
    let megabytes = |path: &Path| told(path, size(path)).map(|bytes| bytes as f64 / 1e6);
    eprintln!("\n{}: {:.1} MB", bundle.display(), megabytes(bundle)?);
    let programs = [&app.daemon, &app.program].map(|name| format!("MacOS/{name}"));
    for part in ["Frameworks", &programs[0], &programs[1], "Resources"] {
        eprintln!("  {part}: {:.1} MB", megabytes(&bundle.join("Contents").join(part))?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // The bundles are the Mac's, and so are the paths.
    #[cfg(unix)]
    #[test]
    fn the_command_line() {
        let options = parse(&["--app", "cal", "--profile", "dist", "--trial", "/tmp/t"]).unwrap();
        assert_eq!((options.app, &*options.profile), ("cal".into(), "dist"));
        assert_eq!(parse(&["--app", "cal"]).unwrap().profile, "release");
        for bad in [&[][..], &["--app"], &["--app", "--release"], &["--app", "a", "--trial", "t"], &["--app", "a", "b"]]
        {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    fn ours(name: &str) -> App {
        App::read(root().join("xtask/apps").join(name)).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn a_trial_is_an_app_of_its_own() {
        let app = ours("calendar");
        let plain = parse(&["--app", "a"]).unwrap();
        let trial = parse(&["--app", "a", "--trial", "/tmp/a&b"]).unwrap();
        assert!(info(&app, &plain, "1.2").contains("<string>dev.duxlabs.calendar</string>"));
        assert!(!info(&app, &plain, "1.2").contains("LSEnvironment"));
        let text = info(&app, &trial, "1.2");
        assert!(text.contains("<string>dev.duxlabs.calendar.trial-a-b</string>") && text.contains("/tmp/a&amp;b"));
        let login = login_plist(&id(&app, &trial), &app.program);
        assert!(login.contains("dev.duxlabs.calendar.trial-a-b.login") && login.contains("MacOS/dux-calendar<"));
    }

    #[test]
    fn each_app_says_what_it_opens_and_why() {
        let options = parse(&["--app", "a"]).unwrap();
        let (calendar, files) = (info(&ours("calendar"), &options, "1"), info(&ours("files"), &options, "1"));
        assert!(calendar.contains("<array><string>webcal</string><string>webcals</string></array>"));
        assert!(!files.contains("CFBundleURLTypes") && files.contains("<string>public.folder</string>"));
        assert!(files.contains("<key>NSDesktopFolderUsageDescription</key><string>To show"));
    }

    #[test]
    fn the_checkouts_own_description_wins() {
        let dir = std::env::temp_dir().join(format!("dux-app-{}", std::process::id()));
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::create_dir_all(dir.join("macos")).unwrap();
        assert!(App::of(&dir).unwrap_err().contains("macos/app.json"));
        fs::write(dir.join("assets/dev.duxlabs.files.svg"), "").unwrap();
        assert_eq!(App::of(&dir).unwrap().name, "Dux Files");
        let own = r#"{"name":"Own","id":"a.b","program":"p","daemon":{"program":"d"}}"#;
        fs::write(dir.join("macos/app.json"), own).unwrap();
        assert_eq!(App::of(&dir).unwrap().name, "Own");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_icon_file_says_its_lengths() {
        let file = icns(&[(b"ic07", vec![1, 2, 3])]);
        assert_eq!(file, [&b"icns\0\0\0\x13ic07\0\0\0\x0b"[..], &[1, 2, 3]].concat());
    }

    #[test]
    fn copies_what_links_point_at() {
        let dir = std::env::temp_dir().join(format!("dux-bundle-{}", std::process::id()));
        let from = dir.join("from");
        fs::create_dir_all(from.join("scripts")).unwrap();
        fs::create_dir_all(dir.join("shared")).unwrap();
        fs::write(dir.join("shared/A.qml"), "a").unwrap();
        fs::write(from.join(".qmlls.ini"), "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("shared"), from.join("DCommon")).unwrap();
        #[cfg(not(unix))]
        fs::rename(dir.join("shared"), from.join("DCommon")).unwrap();
        copy_qml(&from, &dir.join("to")).unwrap();
        let names: Vec<_> = fs::read_dir(dir.join("to")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["DCommon"]);
        assert_eq!(fs::read_to_string(dir.join("to/DCommon/A.qml")).unwrap(), "a");
        assert!(!fs::symlink_metadata(dir.join("to/DCommon")).unwrap().is_symlink());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn bundle_reports_the_first_cyclic_link_but_copies_sibling_aliases() {
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!("dux-cycle-{}", std::process::id()));
        let from = dir.join("from");
        let shared = dir.join("shared");
        fs::create_dir_all(&from).unwrap();
        fs::create_dir_all(&shared).unwrap();
        fs::write(shared.join("A.qml"), "a").unwrap();
        for alias in ["Left", "Right"] {
            symlink(&shared, from.join(alias)).unwrap();
        }
        copy_qml(&from, &dir.join("to")).unwrap();
        for alias in ["Left", "Right"] {
            assert!(dir.join("to").join(alias).join("A.qml").exists());
        }
        symlink(&from, from.join("Loop")).unwrap();
        let error = copy_qml(&from, &dir.join("other")).unwrap_err();
        fs::remove_dir_all(dir).unwrap();
        assert!(error.contains("cycle") && error.matches("Loop").count() == 1, "{error}");
    }
}
