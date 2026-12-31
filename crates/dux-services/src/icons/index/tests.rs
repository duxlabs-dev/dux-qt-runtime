use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::time::SystemTime;

use super::*;

/// The walk without anything that saves work: it asks the system about each entry, each time that a path leads there.
struct Plain<'a> {
    dirs: &'a ScanDirs,
    found: HashMap<String, (i64, String)>,
    ancestors: Vec<PathBuf>,
    link_walks: HashMap<PathBuf, u32>,
}

impl Plain<'_> {
    fn files(env: &Env, theme: &str) -> HashMap<String, String> {
        let dirs = ScanDirs::new(env, theme);
        let mut plain = Plain { dirs: &dirs, found: HashMap::new(), ancestors: Vec::new(), link_walks: HashMap::new() };
        for (root, recursive) in dirs.roots() {
            plain.link_walks.clear();
            plain.directory(root, root, recursive, false);
        }
        plain.found.into_iter().map(|(name, (_, path))| (name, path)).collect()
    }

    fn directory(&mut self, path: &str, root: &str, recursive: bool, linked: bool) {
        let Ok(canonical) = Path::new(path).canonicalize() else { return };
        if self.ancestors.contains(&canonical) {
            return;
        }
        if linked {
            let walks = self.link_walks.entry(canonical.clone()).or_default();
            *walks += 1;
            if *walks > 32 {
                return;
            }
        }
        self.ancestors.push(canonical);
        let directory = format!("{path}/");
        let scores = DirectoryScores::new(self.dirs, &directory, root);
        let mut entries: Vec<_> = fs::read_dir(path).into_iter().flatten().flatten().collect();
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let Ok(name) = entry.file_name().into_string() else { continue };
            let Ok(meta) = fs::metadata(entry.path()) else { continue };
            if meta.is_dir() && recursive {
                let linked = entry.file_type().unwrap().is_symlink();
                self.directory(&format!("{directory}{name}"), root, recursive, linked);
            } else if meta.is_file() {
                self.add_file(&directory, &name, scores, recursive);
            }
        }
        self.ancestors.pop();
    }

    fn add_file(&mut self, directory: &str, file: &str, scores: DirectoryScores, themed: bool) {
        let Some((name, extension)) = file.rsplit_once('.').filter(|(name, _)| !name.is_empty()) else { return };
        if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b)) {
            return;
        }
        let extension = match extension {
            "svg" => Extension::Svg,
            "svgz" => Extension::Svgz,
            "png" => Extension::Png,
            "xpm" if !themed => Extension::Xpm,
            _ => return,
        };
        let score = scores.of(name, extension);
        if self.found.get(name).is_none_or(|best| score > best.0) {
            self.found.insert(name.to_owned(), (score, format!("{directory}{file}")));
        }
    }
}

struct Setup(PathBuf);

impl Setup {
    fn new(number: usize) -> Self {
        let dir = std::env::temp_dir().join(format!("dux-icon-index-{}-{number}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir.canonicalize().unwrap())
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }

    fn env(&self, data: &[&str]) -> Env {
        let data: Vec<String> = data.iter().map(|dir| self.path(dir)).collect();
        Env::from_iter([
            ("HOME", self.path("me")),
            ("XDG_DATA_HOME", self.path("home")),
            ("XDG_CACHE_HOME", self.path("cache")),
            ("XDG_DATA_DIRS", data.join(":")),
        ])
    }

    /// Breaks what is kept, as a crash or a full disk may.
    fn damage(&self, random: &mut Random) {
        let folder = self.env(&[]).app_cache().join("icon-index");
        for file in fs::read_dir(folder).into_iter().flatten().flatten() {
            let mut data = fs::read(file.path()).unwrap();
            let at = random.below(data.len());
            if random.below(2) == 0 {
                data.truncate(at)
            } else {
                data[at] ^= 1 << random.below(8)
            }
            fs::write(file.path(), data).unwrap();
        }
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

/// The files, and whether anything was walked.
fn scan(env: &Env, theme: &str) -> (HashMap<String, String>, bool) {
    let mut table = None;
    let scanned = scan_theme(env, "", theme, &|| false, |files| table = files);
    let table = table.unwrap();
    let names = (0..table.len()).map(|at| table.name(at));
    (names.map(|name| (name.to_owned(), table.path(name).unwrap())).collect(), scanned.walked)
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % limit
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const TOPS: [&str; 6] = ["one/icons", "two/icons", "home/icons", "me/.icons", "one/pixmaps", "store"];
const THEMES: [&str; 4] = ["a", "b", "c", "hicolor"];
const FOLDERS: [&str; 7] = ["48x48/apps", "512x512", "scalable/apps", "scalable", "16/actions", "x/y/z", ""];
const FILES: [&str; 8] = ["p.svg", "p.png", "q.svgz", "q.xpm", "r-symbolic.png", "r.svg", "no name.svg", "s.txt"];

fn some_path(random: &mut Random) -> String {
    let theme = random.pick(&THEMES);
    format!("{}/{theme}/{}", random.pick(&TOPS), random.pick(&FOLDERS))
}

fn some_file(random: &mut Random) -> String {
    // Loose ones, too.
    let folder = if random.below(5) == 0 { random.pick(&TOPS).to_owned() } else { some_path(random) };
    format!("{folder}/{}", random.pick(&FILES))
}

/// One change of the kind that installing, updating and removing applications and themes makes, and some odd ones. Many
/// come to nothing, as what they are about isn't there.
fn change(setup: &Setup, random: &mut Random) -> String {
    let (file, other) = (some_file(random), some_file(random));
    let (folder, folder2) = (some_path(random), some_path(random));
    let to = |path: &str| setup.0.join(path);
    let parent = |path: &str| _ = fs::create_dir_all(to(path).parent().unwrap());
    // From the folder of a file, through as many `..`.
    let relative = |from: &str, target: &str| {
        let up = from.split('/').filter(|part| !part.is_empty()).count() - 1;
        format!("{}{target}", "../".repeat(up))
    };
    parent(&file);
    let link = |target: String, name: &str| {
        parent(name);
        _ = fs::remove_file(to(name));
        _ = symlink(target, to(name));
    };
    match random.below(16) {
        0..=2 => _ = fs::write(to(&file), ""),
        3 => _ = fs::remove_file(to(&file)),
        4 => _ = fs::rename(to(&file), to(&other)),
        5 | 6 => link(relative(&file, &other), &file),
        7 => link(setup.path(&other), &file),
        8 => link(random.pick(&FILES).to_owned(), &file),
        // To a folder, by the name of one.
        9 => link(relative(&format!("{folder}/in"), &folder2), &format!("{folder}/in")),
        10 => link(setup.path(&folder2), folder.trim_end_matches('/')),
        // Odd ways to write a path.
        11 => link(format!("./..//{}/", random.pick(&["apps", "in", "48x48", "p.svg", "."])), &format!("{folder}/in")),
        12 => link(format!("in/../{}", random.pick(&FILES)), &file),
        13 => _ = fs::remove_dir_all(to(&folder)),
        14 => _ = fs::rename(to(&folder), to(&folder2)),
        _ => {
            let index = format!("{}/{}/index.theme", random.pick(&TOPS[..4]), random.pick(&THEMES));
            parent(&index);
            let text = format!("[Icon Theme]\nInherits={},{}\n", random.pick(&THEMES), random.pick(&THEMES));
            _ = fs::write(to(&index), text);
        }
    }
    format!("{file}, {other}, {folder}, {folder2}")
}

/// All directories get the same time, as in a Nix store.
fn level(path: &Path) {
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        if entry.file_type().unwrap().is_dir() {
            level(&entry.path());
        }
    }
    if let Ok(dir) = fs::File::open(path) {
        dir.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1)).unwrap();
    }
}

/// Each start finds what a walk without a cache does, whatever happened since the last one, and the next walks nothing.
#[test]
fn starts_find_every_change() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let mut setups: Vec<_> = (0..150).map(|number| (Setup::new(number), vec!["one", "two"])).collect();
    for (setup, _) in &setups {
        for _ in 0..60 {
            change(setup, &mut random);
        }
    }
    for step in 0..3 {
        let mut starts = Vec::new();
        for (number, (setup, data)) in setups.iter_mut().enumerate() {
            let mut what = format!("{number}, step {step}:");
            for _ in 0..random.below(4) {
                what += &format!(" {};", change(setup, &mut random));
            }
            if random.below(6) == 0 {
                let lists: [&[&str]; 4] = [&["one", "two"], &["two", "one"], &["two"], &["one", "me/.icons", "store"]];
                *data = lists[random.below(4)].to_vec();
            }
            if number % 3 == 0 {
                level(&setup.0.join("one"));
                level(&setup.0.join("store"));
            }
            starts.push((&*setup, setup.env(data), random.pick(&["a", "b"]), what));
        }
        // What changed just now isn't kept.
        std::thread::sleep(Duration::from_millis(2100));
        for (setup, env, theme, what) in starts {
            let plain = Plain::files(&env, theme);
            assert_eq!(scan(&env, theme).0, plain, "{what}");
            let (again, walked) = scan(&env, theme);
            assert_eq!(again, plain, "{what} kept");
            assert!(!walked, "{what} walked again");
            setup.damage(&mut random);
            assert_eq!(scan(&env, theme).0, plain, "{what} damaged");
        }
    }
}

/// NixOS and Flatpak move a link to the new version, and no directory of a theme tells of it.
#[test]
fn a_new_version_behind_a_link_is_found() {
    let setup = Setup::new(1000);
    let write = |name: String| {
        fs::create_dir_all(setup.0.join(&name).parent().unwrap()).unwrap();
        fs::write(setup.0.join(name), "").unwrap();
    };
    let link = |target: &str, name: &str| {
        symlink(target, setup.0.join("new")).unwrap();
        fs::rename(setup.0.join("new"), setup.0.join(name)).unwrap();
    };
    for version in ["v1", "v2"] {
        write(format!("store/{version}/icons/a/48/system-{version}.svg"));
        write(format!("app/{version}/{version}.svg"));
    }
    write("one/icons/a/48/other.svg".into());
    link("store/v1", "current");
    link("v1", "app/active");
    // An application that is gone with the next version.
    link("../../../../app/active/v1.svg", "one/icons/a/48/app.svg");
    let env = setup.env(&["current", "one"]);
    let found = || {
        let (files, _) = scan(&env, "a");
        ["system-v1", "system-v2", "app"].map(|name| files.contains_key(name))
    };
    // What changed just now isn't kept.
    std::thread::sleep(Duration::from_millis(2100));
    assert_eq!(found(), [true, false, true]);
    link("store/v2", "current");
    link("v2", "app/active");
    assert_eq!(found(), [false, true, false]);
}
