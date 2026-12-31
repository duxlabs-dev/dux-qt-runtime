//! Icon themes on disk: the index, the lookup by size, and which files answer a request.

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{TempDir, Wakes};
use dux_services::env::Env;
use dux_services::icons::{Event, IconThemeIndex};
#[cfg(unix)]
use dux_services::icons::{IconFile, IconLookup, IconPaths, IconRequest, icon_files};
use dux_services::log::Logger;

const LIMIT: Duration = Duration::from_secs(10);

struct Setup {
    dir: TempDir,
    wakes: Wakes,
}

impl Setup {
    fn new() -> Self {
        Self { dir: TempDir::new(), wakes: Wakes::default() }
    }

    fn env(&self) -> Env {
        let path = |name: &str| format!("{}{name}", self.dir.path().display());
        let separator = if cfg!(windows) { ";" } else { ":" };
        let dirs = [path(""), path("/1000"), path("/scalable")].join(separator);
        Env::from_iter([("HOME", path("/me")), ("XDG_DATA_HOME", path("/home")), ("XDG_DATA_DIRS", dirs)])
    }

    fn index(&self, theme: &str) -> IconThemeIndex {
        IconThemeIndex::start(&self.env(), theme, &Logger::default(), self.wakes.waker())
    }

    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).to_str().unwrap().to_owned()
    }

    /// Drains until a scan was published, and returns every event until then.
    fn scanned(&self, index: &mut IconThemeIndex) -> Vec<Event> {
        let start = Instant::now();
        let mut events = Vec::new();
        while !events.contains(&Event::RevisionChanged) {
            assert!(self.wakes.wait(LIMIT) && start.elapsed() < LIMIT, "no scan was published: {events:?}");
            events.extend(index.drain());
        }
        events
    }
}

#[cfg(unix)]
#[test]
fn ranks_files() {
    let theme = "icons/sizes/";
    // The name, its files, and which of them is the best.
    let cases: [(&str, &[&str], usize); 28] = [
        ("large", &["48x48/apps/large.png", "512x512/apps/large.png", "1024x1024/apps/large.png"], 1),
        ("below", &["48x48/apps/below.png", "256x256/apps/below.png", "128x128/apps/below.png"], 1),
        ("hicolor", &["64x64/apps/hicolor.png", "48x48@2/apps/hicolor.png"], 1),
        ("papirus", &["1024x1024/apps/papirus.png", "256x256@2x/apps/papirus.png"], 1),
        ("breeze", &["apps/32/breeze.png", "apps/16@3x/breeze.png"], 1),
        ("vector", &["apps/24@3x/vector.svg", "apps/64/vector.svg"], 1),
        ("svgz", &["256x256/apps/svgz.png", "scalable/apps/svgz.svgz"], 1),
        ("small", &["383x383/apps/small.png", "scalable/apps/small.svg"], 1),
        (
            "preferred",
            &[
                "scalable/apps/preferred.svg",
                "128x128/apps/preferred.png",
                "256x256/apps/preferred.png",
                "512x512/apps/preferred.png",
            ],
            3,
        ),
        ("scaled", &["scalable/apps/scaled.svgz", "192x192@2/apps/scaled.png"], 1),
        ("mimetype", &["scalable/mimetypes/mimetype.svg", "512x512/mimetypes/mimetype.png"], 1),
        ("unsized", &["scalable/apps/unsized.png", "scalable/apps/unsized.svg"], 1),
        ("inherited", &["scalable/apps/inherited.svg", "../hicolor/512x512/apps/inherited.png"], 0),
        ("mark-symbolic", &["scalable/apps/mark-symbolic.svg", "512x512/apps/mark-symbolic.png"], 0),
        ("mark-symbolic-rtl", &["scalable/apps/mark-symbolic-rtl.svg", "512x512/apps/mark-symbolic-rtl.png"], 0),
        ("mark.symbolic", &["scalable/apps/mark.symbolic.svg", "512x512/apps/mark.symbolic.png"], 0),
        ("folder", &["symbolic/apps/folder.svg", "symbolic/512x512/apps/folder.png"], 0),
        ("lone-symbolic", &["512x512/apps/lone-symbolic.png"], 0),
        // Numbers and folders outside of the theme say nothing.
        (
            "numbered",
            &["../../1000/icons/sizes/16x16/apps/numbered.png", "../../1000/icons/sizes/scalable/apps/numbered.svg"],
            1,
        ),
        (
            "outside",
            &[
                "../../scalable/icons/sizes/48x48/apps/outside.svg",
                "../../scalable/icons/sizes/512x512/apps/outside.png",
            ],
            1,
        ),
        ("huge", &["2048x2048/apps/huge.png", "1024x1024/apps/huge.png"], 1),
        ("scalable", &["384x384/apps/scalable.svg", "scalable/apps/scalable.svgz"], 1),
        ("zero", &["48x48@0/apps/zero.png", "32x32/apps/zero.png"], 1),
        ("svg", &["scalable/apps/svg.svgz", "scalable/apps/svg.svg"], 1),
        ("loose", &["../../pixmaps/loose.xpm"], 0),
        ("pair", &["../../pixmaps/pair.xpm", "../../pixmaps/pair.png"], 1),
        ("siblings", &["scalable/z/siblings.svg", "scalable/a/siblings.svg"], 1),
        ("nested", &["scalable/nested.svg", "scalable/a/nested.svg"], 1),
    ];
    let setup = Setup::new();
    std::fs::create_dir_all(setup.path(theme)).unwrap();
    for name in cases.iter().flat_map(|(_, files, _)| *files) {
        setup.dir.write(&format!("{theme}{name}"), "");
    }
    setup.dir.write("icons/sizes/scalable/apps/not a name.svg", "");
    setup.dir.write("icons/sizes/scalable/apps/themed.xpm", "");

    let mut index = setup.index("sizes");
    assert_eq!(index.file("large"), None);
    assert_eq!(setup.scanned(&mut index), [Event::RevisionChanged]);
    for (icon, files, best) in cases {
        let expected = Path::new(&setup.path(&format!("{theme}{}", files[best]))).canonicalize().unwrap();
        assert_eq!(index.file(icon).as_deref().map(Path::new), Some(&*expected), "{icon}");
    }
    assert_eq!(index.file("not a name"), None);
    assert_eq!(index.file("themed"), None);
}

#[test]
fn follows_the_theme() {
    let setup = Setup::new();
    for theme in ["a", "b"] {
        setup.dir.write(&format!("icons/{theme}/scalable/places/icon.svg"), "");
    }
    setup.dir.write("icons/child/index.theme", "[Icon Theme]\nInherits=\"b\", a\n");
    let file = |theme: &str| setup.path(&format!("icons/{theme}/scalable/places/icon.svg"));
    let mut index = setup.index("b");

    index.file("icon");
    setup.scanned(&mut index);
    assert_eq!(index.file("icon").as_deref().map(Path::new), Some(Path::new(&file("b"))));

    index.set_theme("a");
    let all = [Event::ThemeChanged, Event::ThemeRevisionChanged, Event::RevisionChanged];
    assert_eq!(setup.scanned(&mut index), all);
    assert_eq!(index.file("icon").as_deref().map(Path::new), Some(Path::new(&file("a"))));
    assert_eq!((index.theme_revision(), index.revision()), (1, 2));

    index.set_theme("a");
    assert_eq!(index.drain().count(), 0);
    index.set_theme("child");
    setup.scanned(&mut index);
    assert_eq!(index.file("icon").as_deref().map(Path::new), Some(Path::new(&file("b"))));
    index.set_theme("");
    assert_eq!(index.theme(), "b");

    // The index ends on the last of several.
    for theme in ["a", "b", "a", "child", "a"] {
        index.set_theme(theme);
    }
    setup.scanned(&mut index);
    assert_eq!(index.file("icon").as_deref().map(Path::new), Some(Path::new(&file("a"))));
    assert!(!setup.wakes.wait(Duration::from_millis(200)) || index.drain().count() == 0);
}

#[test]
fn rescans_for_new_applications() {
    let setup = Setup::new();
    setup.dir.write("icons/a/apps/one.svg", "");
    let mut index = setup.index("a");
    index.watch();
    index.set_theme("a");
    // Too early to matter: the first scan is still to come.
    index.applications_changed();
    setup.scanned(&mut index);
    setup.dir.write("icons/a/apps/two.svg", "");
    index.applications_changed();
    assert_eq!(setup.scanned(&mut index), [Event::RevisionChanged]);
    assert!(index.file("two").is_some());
}

/// Programs that only set the theme draw the icons of new applications, too.
#[test]
fn new_applications_are_told_to_those_who_only_set_the_theme() {
    let setup = Setup::new();
    let mut index = setup.index("");
    index.set_theme("a");
    setup.dir.write("icons/a/apps/new.svg", "");
    index.applications_changed();
    assert!(setup.scanned(&mut index).contains(&Event::RevisionChanged));
    assert!(index.file("new").is_some());
}

/// Without a bound this scan takes hours.
#[cfg(unix)]
#[test]
fn indexes_cross_linked_folders() {
    let setup = Setup::new();
    let folder = |i: usize| setup.path(&format!("icons/linked/folder{i}"));
    for i in 0..12 {
        setup.dir.write(&format!("icons/linked/folder{i}/linked{i}.svg"), "");
        for j in (0..12).filter(|j| *j != i) {
            std::os::unix::fs::symlink(folder(j), format!("{}/link{j}", folder(i))).unwrap();
        }
    }
    let mut index = setup.index("linked");
    index.file("");
    setup.scanned(&mut index);
    assert!((0..12).all(|i| index.file(&format!("linked{i}")).is_some()));
}

#[cfg(unix)]
fn lookup(setup: &Setup, theme: &str) -> IconLookup {
    let paths = IconPaths::new(&setup.env());
    IconLookup::new(paths, theme, "")
}

#[cfg(unix)]
#[test]
fn looks_up_by_size() {
    let setup = Setup::new();
    let index = "[Icon Theme]\nInherits=parent\n[16]\nSize=16\nType=Fixed\n[16@2]\nSize=16\nScale=2\nType=Fixed\n\
                 [48]\nSize=48\n[any]\nSize=64\nMinSize=8\nMaxSize=512\nType=Scalable\n[gone]\nType=Fixed\n";
    setup.dir.write("icons/child/index.theme", index);
    setup.dir.write("icons/parent/index.theme", "[Icon Theme]\n[24]\nSize=24\n");
    for name in ["child/16/a.png", "child/16@2/a.png", "child/48/a.png", "child/any/a.svg", "parent/24/a-b.png"] {
        setup.dir.write(&format!("icons/{name}"), "");
    }
    setup.dir.write("icons/child/48/only.png", "");
    setup.dir.write("pixmaps/loose.xpm", "");
    let lookup = lookup(&setup, "child");
    let find = |name: &str, size, scale| {
        let file = lookup.icon(name)?.file(size, scale).to_str()?.to_owned();
        Some(file.strip_prefix(&setup.path("")).unwrap().to_owned())
    };
    let found = |name: &str| Some(name.to_owned());
    assert_eq!(find("a", 16, 1), found("icons/child/16/a.png"));
    assert_eq!(find("a", 16, 2), found("icons/child/16@2/a.png"));
    assert_eq!(find("a", 47, 1), found("icons/child/48/a.png"));
    assert_eq!(find("a", 200, 1), found("icons/child/any/a.svg"));
    assert_eq!(find("only", 200, 2), found("icons/child/48/only.png"));
    // The parent has the whole name, and is asked before the name is shortened.
    assert_eq!(find("a-b", 16, 1), found("icons/parent/24/a-b.png"));
    assert_eq!(find("a-c-d", 16, 1), found("icons/child/16/a.png"));
    assert_eq!(find("loose", 16, 1), found("pixmaps/loose.xpm"));
    assert_eq!(find("none", 16, 1), None);
    setup.dir.write("pixmaps/a-c-d.png", "");
    setup.dir.write("pixmaps/loose-name.svg", "");
    for name in ["a-b", "a-c-d", "loose-name", "missing-name", ""] {
        assert_eq!(lookup.has_icon(name), lookup.icon(name).is_some_and(|i| i.name == name), "{name}");
    }
    assert!(lookup.has_icon("a") && !lookup.has_icon("a-c") && lookup.has_icon("loose"));
}

/// What Qt 6 takes from a theme with directories of all kinds.
#[cfg(unix)]
#[test]
fn rather_shrinks_than_grows() {
    let setup = Setup::new();
    let index = "[Icon Theme]\n[16]\nSize=16\nType=Fixed\n[16x2]\nSize=16\nScale=2\nType=Fixed\n[22x2]\nSize=22\nScale=2\n\
                 Type=Fixed\n[32]\nSize=32\nType=Fixed\n[48t]\nSize=48\nThreshold=4\n[64]\nSize=64\nType=Fixed\n[128]\nSize=128\n\
                 Type=Fixed\n[any]\nSize=64\nMinSize=24\nMaxSize=100\nType=Scalable\n";
    setup.dir.write("icons/t/index.theme", index);
    let cases: [(&[&str], &[(u32, &str)]); 5] = [
        (&["16x2", "32", "64"], &[(12, "16x2"), (30, "16x2"), (32, "32"), (34, "64"), (200, "64")]),
        (&["16x2", "22x2", "64", "128"], &[(30, "16x2"), (32, "22x2"), (43, "22x2"), (44, "64"), (65, "128")]),
        (&["32", "48t", "64"], &[(32, "32"), (34, "48t"), (56, "48t"), (60, "64"), (65, "48t"), (200, "48t")]),
        (&["32", "128", "any"], &[(30, "any"), (32, "32"), (34, "any"), (110, "any"), (120, "128"), (130, "any")]),
        (&["16", "32"], &[(16, "16"), (18, "32"), (200, "32")]),
    ];
    for (i, (dirs, _)) in cases.iter().enumerate() {
        for dir in *dirs {
            setup.dir.write(&format!("icons/t/{dir}/icon{i}.svg"), "");
        }
    }
    let lookup = lookup(&setup, "t");
    for (i, (_, expected)) in cases.iter().enumerate() {
        let icon = lookup.icon(&format!("icon{i}")).unwrap();
        for (size, dir) in *expected {
            let end = format!("{dir}/icon{i}.svg");
            assert!(icon.file(*size, 1).ends_with(&end), "{size} of {dir}: {:?}", icon.file(*size, 1));
        }
    }
}

#[cfg(unix)]
#[test]
fn answers_requests() {
    let setup = Setup::new();
    let svg = "<svg><style id='current-color-scheme'>.ColorScheme-Text{color:#000}</style></svg>";
    setup.dir.write("icons/t/index.theme", "[Icon Theme]\n[16]\nSize=16\n");
    let themed = setup.dir.write("icons/t/16/icon.svg", svg);
    let tray = setup.dir.write("tray/icon2.png", "png");
    let file = setup.dir.write("file.svg", svg);
    let lookup = lookup(&setup, "t");
    let answer = |id: String| icon_files(&lookup, &IconRequest::parse(&id), 16, 1);
    let plain = |path: &Path| vec![IconFile { path: path.to_owned(), color: None }];

    assert_eq!(answer("icon".into()), plain(&themed));
    assert_eq!(answer("none?fallback=icon&rev=4".into()), plain(&themed));
    assert_eq!(answer("none".into()), []);
    // The extension of a tray icon can be left out, and the directory it came in ignored.
    let dir = setup.path("tray");
    assert_eq!(answer(format!("icon2?path={dir}")), plain(&tray));
    assert_eq!(answer(format!("sub/icon2.png?path={}", &dir[1..])), plain(&tray));
    assert_eq!(answer(format!("{}?color=ff0000", file.display())), plain(&file));

    let colored = answer("icon?color=ff0000".into());
    assert_eq!(colored, [IconFile { path: themed, color: Some("ff0000".into()) }]);
    assert_eq!(String::from_utf8(colored[0].read().unwrap()).unwrap(), svg.replace("#000", "#ff0000"));
    assert_eq!(plain(&file)[0].read().unwrap(), svg.as_bytes());
}

/// Random themes and style sheets, against Qt itself. They need a program that answers for it, which stands outside of
/// this repository as it is C++:
///
/// ```sh
/// DUX_QT_ICONS=/path/to/icons cargo test -p dux-services --test icons -- --ignored
/// ```
#[cfg(unix)]
mod oracle {
    use super::*;
    use std::io::Write;
    use std::process::{Command, Stdio};

    fn ask(questions: &str) -> Vec<String> {
        let program = std::env::var_os("DUX_QT_ICONS").expect("DUX_QT_ICONS names the program");
        let mut child = Command::new(program)
            .env("QT_QPA_PLATFORM", "offscreen")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let questions = questions.to_owned();
        let writer = std::thread::spawn(move || input.write_all(questions.as_bytes()));
        let output = child.wait_with_output().unwrap();
        writer.join().unwrap().unwrap();
        String::from_utf8(output.stdout).unwrap().lines().map(str::to_owned).collect()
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

    #[test]
    #[ignore = "needs Qt"]
    fn lookups_match() {
        let names = ["a", "a-b", "a-b-c", "a-b-symbolic", "d", "d-e", "x.y"];
        let themes = ["one", "two", "three", "hicolor", "missing"];
        let dirs = ["16x16/apps", "16x16@2x/apps", "24/x", "48x48/apps", "scalable/apps", "Upper", "s/16"];
        let mut random = Random(0x9e37_79b9_7f4a_7c15);
        for round in 0..60 {
            let setup = Setup::new();
            let mut questions = String::new();
            for theme in &themes[..4] {
                for base in ["icons", "more"] {
                    if random.below(3) == 0 {
                        continue;
                    }
                    let mut index = String::from("[Icon Theme]\nName=x\n");
                    if random.below(2) == 0 {
                        index += &format!("Inherits={},{}\n", random.pick(&themes), random.pick(&themes));
                    }
                    for dir in dirs {
                        if random.below(2) == 0 {
                            continue;
                        }
                        index += &format!("[{dir}]\nSize={}\n", [16, 22, 24, 48, 64][random.below(5)]);
                        for (key, values) in [
                            ("Type", ["Fixed", "Scalable", "Threshold"]),
                            ("Scale", ["1", "2", "3"]),
                            ("MinSize", ["8", "16", "24"]),
                            ("MaxSize", ["64", "128", "48"]),
                            ("Threshold", ["1", "4", "8"]),
                        ] {
                            if random.below(2) == 0 {
                                index += &format!("{key}={}\n", random.pick(&values));
                            }
                        }
                        for name in names {
                            if random.below(4) == 0 {
                                let extension = random.pick(&["png", "svg", "xpm"]);
                                setup.dir.write(&format!("{base}/{theme}/{dir}/{name}.{extension}"), "");
                            }
                        }
                    }
                    if random.below(4) != 0 {
                        setup.dir.write(&format!("{base}/{theme}/index.theme"), index);
                    }
                }
            }
            for name in names {
                if random.below(3) == 0 {
                    setup.dir.write(&format!("loose/{name}.{}", random.pick(&["png", "svg", "xpm"])), "");
                }
            }
            let (icons, more, loose) = (setup.path("icons"), setup.path("more"), setup.path("loose"));
            let (theme, fallback) = (random.pick(&themes), random.pick(&["", "two", "three"]));
            questions += &format!("search\t{icons}\t{more}\nloose\t{loose}\nfallback\t{fallback}\ntheme\t{theme}\n");
            let paths = IconPaths { themes: vec![icons.into(), more.into()], loose: vec![loose.into()] };
            let lookup = IconLookup::new(paths, theme, fallback);
            let mut found = Vec::new();
            for name in names.into_iter().chain(["a-b-x", "d-e-f-g", "none", "none-a"]) {
                questions += &format!("has\t{name}\n");
                found.push((format!("has {name}"), u8::from(lookup.has_icon(name)).to_string()));
                for (size, scale) in [(16, 1), (16, 2), (22, 1), (32, 1), (48, 2), (24, 3), (256, 1)] {
                    questions += &format!("find\t{name}\t{size}\t{scale}\n");
                    let file = lookup.icon(name).map(|i| i.file(size, scale).to_str().unwrap().to_owned());
                    found.push((format!("find {name} {size} {scale}"), file.unwrap_or("-".into())));
                }
            }
            let expected = ask(&questions);
            assert_eq!(expected.len(), found.len());
            for (expected, (question, found)) in expected.into_iter().zip(found) {
                assert_eq!(found, expected, "round {round}, theme {theme:?}, fallback {fallback:?}: {question}");
            }
        }
    }

    #[test]
    #[ignore = "needs Qt"]
    fn recolored_sheets_match() {
        let parts = [
            "<style",
            " ",
            "\n",
            "id",
            "=",
            "\"",
            "'",
            "current-color-scheme",
            ">",
            "/>",
            "</style>",
            "}",
            "{",
            ";",
            ".ColorScheme-Text",
            "color",
            ":",
            "#444",
            "/*",
            "*/",
            "<![CDATA[",
            "a",
            ".B",
            "stop-",
            "\u{e9}",
            ".ColorScheme-Text{color:#444;}",
            ".ColorScheme-Text {",
            "color:",
            "}",
            "<style id=\"current-color-scheme\">",
            "<style type='a' id = 'current-color-scheme' >",
            ".ColorScheme-Text{color:#444;}",
            ".ColorScheme-Text { color",
            "/* x */",
        ];
        let setup = Setup::new();
        let mut random = Random(0x2545_f491_4f6c_dd1d);
        let mut questions = String::new();
        let mut found = Vec::new();
        for case in 0..5000 {
            let mut text = String::new();
            if random.below(3) != 0 {
                text += "<style id=\"current-color-scheme\">";
            }
            for _ in 0..random.below(24) {
                text += random.pick(&parts);
            }
            if random.below(3) != 0 {
                text += "</style>";
            }
            let path = setup.dir.write(&format!("{case}.svg"), &text);
            questions += &format!("recolor\t{}\t123456\n", path.display());
            let hex = |data: Vec<u8>| data.iter().map(|b| format!("{b:02x}")).collect::<String>();
            found.push((
                text.clone(),
                dux_services::icons::recolor_svg(text.as_bytes(), "123456").map_or("-".into(), hex),
            ));
        }
        let expected = ask(&questions);
        let recolored = expected.iter().filter(|e| *e != "-").count();
        assert!(recolored > 300, "{recolored} are too few to tell");
        for (expected, (text, found)) in expected.into_iter().zip(found) {
            assert_eq!(found, expected, "{text:?}");
        }
    }
}

#[cfg(unix)]
#[test]
fn prepared_directories_follow_theme_order_and_refresh_on_restart() {
    let setup = Setup::new();
    setup.dir.write("icons/theme/index.theme", "[Icon Theme]\nInherits=base\n[a]\nSize=16\n[b]\nSize=48\n");
    setup.dir.write("icons/base/index.theme", "[Icon Theme]\nInherits=theme\n[a]\nSize=32\n");
    setup.dir.write("icons/theme/a/view.png", "");
    setup.dir.write("icons/theme/a/view.svg", "");
    setup.dir.write("icons/theme/b/view.png", "");
    setup.dir.write("icons/base/a/view-full.svg", "");
    setup.dir.write("pixmaps/view-small.xpm", "");
    setup.dir.write("pixmaps/loose.xpm", "");
    let cache = setup.dir.path().join("cache");
    let restart = || {
        let plain = lookup(&setup, "theme");
        let indexed = lookup(&setup, "theme");
        indexed.prepare(&cache);
        for name in ["view", "view-full", "view-small", "loose", "new", "other", "absent", ""] {
            assert_eq!(indexed.icon(name), plain.icon(name), "{name}");
            assert_eq!(indexed.has_icon(name), plain.has_icon(name), "{name}");
        }
        indexed
    };
    assert!(!restart().has_icon("new"));
    let stamps = || {
        std::fs::read_dir(&cache)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (e.path(), e.metadata().unwrap().modified().unwrap())
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let files = stamps();
    assert!(!files.is_empty());
    assert!(restart().has_icon("view"));
    assert_eq!(files, stamps());
    for path in files.keys() {
        std::fs::write(path, b"short").unwrap();
    }
    assert!(restart().has_icon("view-full"));
    setup.dir.write("icons/theme/b/new.svg", "");
    setup.dir.write("icons/base/a/other.png", "");
    let updated = restart();
    assert!(updated.has_icon("new"));
    assert!(updated.has_icon("other"));
}

#[cfg(unix)]
#[test]
fn circular_inheritance() {
    let setup = Setup::new();
    for (theme, parent) in [("first", "second"), ("second", "first")] {
        setup.dir.write(
            &format!("icons/{theme}/index.theme"),
            format!("[Icon Theme]\nInherits={parent}\nDirectories=16\n[16]\nSize=16\n"),
        );
    }
    setup.dir.write("icons/second/16/found.png", "");
    let lookup = lookup(&setup, "first");
    assert!(lookup.has_icon("found"));
    assert!(!lookup.has_icon("missing"));
    let mut index = setup.index("first");
    index.file("");
    setup.scanned(&mut index);
    assert!(index.file("found").is_some());
    assert!(index.file("missing").is_none());
}
