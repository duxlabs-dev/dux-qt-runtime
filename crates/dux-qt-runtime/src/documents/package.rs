//! Build-time units and the evidence for skipping the root's type check.
//! Only the host can select the directory. Like the executable it must come from a trusted installation.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Component;

use dux_engine::Engine;
use dux_services::launch;
use serde::{Deserialize, Serialize};

use super::*;

const MANIFEST: &str = "manifest";
const LIMIT: u64 = 8 << 20;

fn version() -> String {
    format!("rune-1 {} {}\n", env!("DUX_BUILD"), cache::VERSION)
}

#[derive(Default, Serialize, Deserialize)]
struct Checks {
    root: PathBuf,
    style: String,
    /// None records a failed lookup, not an empty document.
    sources: BTreeMap<PathBuf, Option<(u64, bool)>>,
    folders: BTreeMap<PathBuf, Option<u64>>,
    checked: BTreeSet<PathBuf>,
}

fn listing(dir: &Path) -> Option<u64> {
    dir.is_dir().then(|| xxh3_64(names(dir).join("\0").as_bytes()))
}

fn local(path: &Path) -> bool {
    path.components().all(|c| matches!(c, Component::Normal(_)))
}

pub(crate) struct Package {
    dir: PathBuf,
    units: BTreeMap<PathBuf, u64>,
    checks: Option<Checks>,
}

impl Package {
    pub(super) fn building(&self) -> bool {
        self.checks.is_none()
    }

    pub(crate) fn open(dir: &Path) -> Option<Self> {
        let mut bytes = Vec::new();
        fs::File::open(dir.join(MANIFEST)).ok()?.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > LIMIT {
            return None;
        }
        let entry = bytes.strip_prefix(version().as_bytes())?;
        let (sum, data) = entry.split_at_checked(8)?;
        if xxh3_64(data).to_le_bytes() != sum {
            return None;
        }
        let (units, checks) = serde_json::from_slice(data).ok()?;
        Some(Self { dir: dir.to_owned(), units, checks: Some(checks) })
    }

    pub(super) fn load(&self, root: &Path, url: &str, source: &str) -> Option<Unit> {
        let path = path_of(url)?;
        let relative = path.strip_prefix(root).ok()?;
        if !local(relative) {
            return None;
        }
        cache::packaged(&self.dir, &url_of(relative), url, source, *self.units.get(relative)?)
    }

    fn record(shared: &Shared) -> Option<Checks> {
        let state = shared.lock();
        // Conditional directives run in the installed environment. Even with no proof, individual units
        // can be used whenever the text after preprocessing matches.
        if state.conditions {
            return None;
        }
        let relative = |p: &Path| p.strip_prefix(&shared.root).ok().filter(|p| local(p)).map(Path::to_owned);
        let mut checks =
            Checks { root: relative(&shared.root_file)?, style: shared.environment().into(), ..Checks::default() };
        let checked: HashSet<_> = state.notes.checked.iter().collect();
        let entries: BTreeMap<_, _> = state.entries.iter().collect();
        for (path, e) in entries {
            if matches!(e.file, File::Waiting) {
                continue;
            }
            let name = relative(path)?;
            if checked.contains(&xxh3_64(url_of(path).as_bytes())) {
                checks.checked.insert(name.clone());
            }
            checks.sources.insert(name, e.stamp.map(|_| (e.hash, e.json)));
        }
        for dir in state.folders.keys().chain(state.notes.listed.keys()) {
            checks.folders.insert(relative(dir)?, listing(dir));
        }
        Some(checks)
    }

    pub(super) fn trusted(&self, shared: &Shared) -> HashSet<u64> {
        let Some(proof) = &self.checks else { return HashSet::new() };
        if shared.custom_types
            || !shared.replacements.is_empty()
            || !shared.imports.is_empty()
            || proof.style != shared.environment()
            || !local(&proof.root)
            || shared.root.join(&proof.root) != shared.root_file
            || proof.folders.iter().any(|(p, hash)| !local(p) || listing(&shared.root.join(p)) != *hash)
        {
            return HashSet::new();
        }
        // Reuse exactly the bytes we checked on both the watch scan and the demand path.
        let mut inputs = HashMap::new();
        for (name, expected) in &proof.sources {
            if !local(name) {
                return HashSet::new();
            }
            let path = shared.root.join(name);
            let (stamp, source) = source_of(&path);
            match (source, expected) {
                (Ok((text, json)), Some((hash, kind))) if json == *kind && xxh3_64(text.as_bytes()) == *hash => {
                    inputs.insert(path, (stamp, text, json));
                }
                (Err(e), None) if e.kind() == io::ErrorKind::NotFound => {}
                _ => return HashSet::new(),
            }
        }
        shared.lock().inputs = inputs;
        proof
            .checked
            .iter()
            .filter(|p| proof.sources.get(*p).is_some_and(Option::is_some))
            .map(|name| xxh3_64(url_of(&shared.root.join(name)).as_bytes()))
            .collect()
    }
}

fn walk(dir: &Path, ancestors: &mut Vec<PathBuf>, paths: &mut BTreeSet<PathBuf>) -> io::Result<()> {
    let here = real(dir)?;
    if ancestors.contains(&here) {
        return Ok(());
    }
    ancestors.push(here);
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            if !entry.file_name().to_string_lossy().starts_with('.') {
                walk(&path, ancestors, paths)?;
            }
        } else if path.is_file() {
            match path.extension().and_then(|e| e.to_str()) {
                Some("qml" | "js" | "mjs") => _ = paths.insert(path),
                Some("json") if path.with_extension("").extension().is_some_and(|e| e == "qml") => {
                    paths.insert(path.with_extension(""));
                }
                _ => {}
            }
        }
    }
    ancestors.pop();
    Ok(())
}

fn invalid(message: impl std::fmt::Debug) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("{message:?}"))
}

#[derive(PartialEq)]
pub(crate) enum Check {
    Root,
    Verbose,
    Strict,
}
pub(crate) fn build(config: &Path, dir: &Path, mode: Check) -> io::Result<()> {
    let mut skipped = 0;
    let mut report = |path: &Path, error: io::Error| {
        skipped += 1;
        if mode != Check::Root {
            eprintln!("{} skipped during package checking: {error}", path.display());
        }
    };
    let file = if config.is_dir() { config.join("shell.qml") } else { config.to_owned() };
    // The URL resolver removes parent components. Use the same base even if the build step
    // reached its staging directory via "..". Keep a symlink at the entry point itself intact.
    let path = std::path::absolute(file)?;
    let file = real(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?
        .join(path.file_name().ok_or(io::ErrorKind::InvalidInput)?);
    let root = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::metadata(&file)?;
    let mut paths = BTreeSet::new();
    walk(root, &mut Vec::new(), &mut paths)?;
    fs::create_dir_all(dir)?;
    if fs::read_dir(dir)?.next().is_some() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "use an empty output directory"));
    }
    // Mirror the style and explicit environment of a fresh installation, independent of the build host.
    let env = Env::default();
    let pragmas = launch::Pragmas::parse(&read(&file)?, &env, &Default::default())
        .ok_or_else(|| invalid("invalid root pragmas"))?;
    let env = launch::apply(&pragmas.env_changes(&env), &env);
    let mut units = BTreeMap::new();
    for path in &paths {
        let (_, source) = source_of(path);
        let (text, json) = source?;
        let url = url_of(path.strip_prefix(root).map_err(invalid)?);
        let text = preprocess::prepare(&url, &text, json, &env).map_err(invalid)?;
        let unit = match dux_qml::compile(&url, &text) {
            Ok(unit) => unit,
            // An app may ship unrelated scripts for other interpreters. If imported by the root,
            // the ordinary checker below still reports their errors and fails the build.
            Err(errors) if path.extension().is_some_and(|ext| ext == "js" || ext == "mjs") => {
                report(path, invalid(errors));
                continue;
            }
            Err(errors) => return Err(invalid(errors)),
        };
        units.insert(path.strip_prefix(root).map_err(invalid)?.to_owned(), cache::publish(dir, &text, &unit)?);
    }
    // Run the regular checker over the staged units with no workers, user cache or application objects.
    let package = Arc::new(Package { dir: dir.to_owned(), units, checks: None });
    let mut app = crate::App::new();
    app.package = Some(package.clone());
    let docs = Documents::open_with(&file, None, env.clone(), None, Vec::new(), &app);
    let engine = Engine::new(docs.clone());
    crate::generation::register_config(&engine, &env, &pragmas);
    engine.load(&url_of(&file)).map_err(invalid)?;
    // Loaders can select a sibling by name without a type reference in the root.
    // A failed check of an optional entry must not mark any of its new documents as trusted.
    for path in &paths {
        if path != &file && path.parent() == Some(root) && path.extension().is_some_and(|ext| ext == "qml") {
            let extra = Engine::new(docs.clone());
            crate::generation::register_config(&extra, &env, &pragmas);
            if let Err(errors) = extra.load(&url_of(path)) {
                report(path, invalid(errors));
            }
        }
    }
    if mode == Check::Strict && skipped > 0 {
        return Err(invalid(format!("{skipped} optional package checks failed")));
    }
    let proof = Package::record(&docs.shared).unwrap_or_default();
    let units = package.units.len();
    let data = serde_json::to_vec(&(&package.units, &proof))?;
    if data.len() as u64 + 8 + version().len() as u64 > LIMIT {
        return Err(invalid("too many inputs"));
    }
    let mut out = fs::File::create_new(dir.join(MANIFEST))?;
    out.write_all(version().as_bytes())?;
    out.write_all(&xxh3_64(&data).to_le_bytes())?;
    out.write_all(&data)?;
    println!("{units} units, {} inputs, {} checked documents", proof.sources.len(), proof.checked.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn fixture(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(
            dir.join("shell.qml"),
            r#"import QtQuick
import "read.js" as Data
Item {
    width: Data.value()
    property url icon: Qt.resolvedUrl("icons/a.png")
}"#,
        )
        .unwrap();
        fs::write(dir.join("read.js"), "function value() { return 12 }").unwrap();
        fs::write(dir.join("Extra.qml"), "import QtQuick\nItem {}").unwrap();
    }

    fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        names(dir).into_iter().map(|n| (n.clone(), fs::read(dir.join(n)).unwrap())).collect()
    }

    fn open(root: &Path, cache: &Path, dir: &Path) -> Documents {
        let mut app = crate::App::new();
        app.package = Package::open(dir).map(Arc::new);
        Documents::open_with(
            &root.join("shell.qml"),
            Some(cache.into()),
            Env::default().with("QT_QUICK_CONTROLS_STYLE", "Fusion"),
            None,
            Vec::new(),
            &app,
        )
    }

    fn width(docs: &Documents, url: &str) -> f64 {
        let e = Engine::new(docs.clone());
        crate::generation::register(&e, &Env::default());
        let o = e.create(url).unwrap();
        let n = o.get_named("width").unwrap().number();
        let icon = o.get_named("icon").unwrap();
        assert_eq!(icon.text().as_ref(), resolve_url(url, "icons/a.png"));
        o.destroy();
        e.shut_down();
        n
    }

    /// DUX_CONFIG=/path/to/shell.qml cargo test --release -p dux-qt-runtime package_validation -- --ignored --nocapture
    #[test]
    #[ignore = "needs a staged config"]
    fn package_validation() {
        let file = PathBuf::from(std::env::var_os("DUX_CONFIG").unwrap()).canonicalize().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        build(&file, tmp.path(), Check::Root).unwrap();
        let package = Package::open(tmp.path()).unwrap();
        let checks = package.checks.as_ref().unwrap();
        let env = Env::default().with("QT_QUICK_CONTROLS_STYLE", &checks.style);
        let mut app = crate::App::new();
        app.package = Some(Arc::new(Package { dir: tmp.path().into(), units: BTreeMap::new(), checks: None }));
        let docs = Documents::open_with(&file, None, env, None, Vec::new(), &app);
        let mut times = Vec::new();
        for _ in 0..11 {
            docs.shared.lock().inputs.clear();
            let start = std::time::Instant::now();
            let packaged = Package::open(tmp.path()).unwrap();
            let checked = packaged.trusted(&docs.shared);
            times.push(start.elapsed());
            assert!(!checked.is_empty());
            assert_eq!(checked.len(), checks.checked.len());
        }
        times.sort_unstable();
        println!("{} inputs, {} folders, median {:?} over 11", checks.sources.len(), checks.folders.len(), times[5]);
    }

    #[test]
    fn reproducible_relocated_and_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("different # address");
        let out = tmp.path().join("out");
        let other = tmp.path().join("other");
        let user = tmp.path().join("user");
        fixture(&a);
        fixture(&b);
        build(&b.join("../a"), &out, Check::Root).unwrap();
        build(&b.join("shell.qml"), &other, Check::Root).unwrap();
        let original = files(&out);
        assert_eq!(original, files(&other));
        let old = SystemTime::now() - Duration::from_secs(172800);
        for name in original.keys() {
            fs::File::open(out.join(name)).unwrap().set_modified(old).unwrap();
        }
        let url = url_of(&b.join("shell.qml"));
        let docs = open(&b, &user, &out);
        assert!(docs.trusts(&url));
        let unit = docs.unit(&url).unwrap();
        assert_eq!(unit.head().unwrap().url, url);
        assert_eq!(&*unit.tree().unwrap().url, url);
        assert_eq!(width(&docs, &url), 12.);
        docs.wait();
        assert!(names(&user).is_empty());
        assert_eq!(files(&out), original);
        for name in original.keys() {
            assert_eq!(fs::metadata(out.join(name)).unwrap().modified().unwrap(), old);
        }

        let script = b.join("read.js");
        let time = fs::metadata(&script).unwrap().modified().unwrap();
        fs::write(&script, "function value() { return 13 }").unwrap();
        fs::File::open(&script).unwrap().set_modified(time).unwrap();
        let docs = open(&b, &user, &out);
        assert!(!docs.trusts(&url));
        assert_eq!(width(&docs, &url), 13.);
        docs.wait();
        assert_eq!(names(&user).len(), 1);
        fixture(&b);
        fs::write(b.join("Shadow.qml"), "import QtQuick\nItem {}").unwrap();
        assert!(!open(&b, &user, &out).trusts(&url));
    }

    #[test]
    fn packaged_start_remembers_the_watch_list_without_mapping_every_unit() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("src");
        let out = tmp.path().join("out");
        let user = tmp.path().join("user");
        fixture(&root);
        let file = root.join("shell.qml");
        let extra = root.join("Extra.qml");
        let place = Known::place(&user, &file);
        build(&root, &out, Check::Root).unwrap();
        thread::sleep(crate::known::CERTAIN * 2);
        let docs = open(&root, &user, &out);
        assert_eq!(width(&docs, &url_of(&file)), 12.);
        docs.wait();
        docs.remember();
        for _ in 0..6000 {
            if place.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(place.exists());
        let docs = open(&root, &user, &out);
        docs.wait();
        assert!(docs.trusts(&url_of(&file)));
        assert!(matches!(docs.shared.lock().entries[&extra].file, File::Trimmed));
        assert_eq!(width(&docs, &url_of(&file)), 12.);
        assert!(docs.unit(&url_of(&extra)).is_ok());
        fs::write(&extra, "import QtQuick\nItem { width: 42 }").unwrap();
        let docs = open(&root, &user, &out);
        docs.wait();
        assert!(docs.shared.lock().notes.before.is_none());
        assert!(docs.unit(&url_of(&extra)).is_ok());
    }

    #[test]
    fn bad_entry_is_local_and_bad_manifest_rejects_the_package() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("src");
        let out = tmp.path().join("out");
        let user = tmp.path().join("user");
        fixture(&root);
        build(&root, &out, Check::Root).unwrap();
        let url = url_of(&root.join("shell.qml"));
        let units = files(&out);
        let (entry, bytes) = units
            .iter()
            .find(|(key, data)| key.ends_with(".packed") && data.windows(9).any(|s| s == b"shell.qml"))
            .unwrap();
        // Each in a new directory: a package that is in use isn't written to, which Windows sees to.
        let with = |name: &str, file: &str, bytes: &[u8]| {
            let out = tmp.path().join(name);
            fs::create_dir(&out).unwrap();
            units.iter().for_each(|(name, bytes)| fs::write(out.join(name), bytes).unwrap());
            fs::write(out.join(file), bytes).unwrap();
            out
        };
        for n in [0, 1, 31, bytes.len() - 1] {
            let out = with(&n.to_string(), entry, &bytes[..n]);
            let docs = open(&root, &user, &out);
            assert_eq!(width(&docs, &url), 12.);
            docs.wait();
            assert_eq!(names(&user).len(), 1);
            assert_eq!(fs::metadata(out.join(entry)).unwrap().len(), n as u64);
        }
        let mut manifest = units[MANIFEST].clone();
        manifest[0] ^= 1;
        let out = with("manifest", MANIFEST, &manifest);
        assert!(Package::open(&out).is_none());
        assert!(!open(&root, &user, &out).trusts(&url));
    }
}
