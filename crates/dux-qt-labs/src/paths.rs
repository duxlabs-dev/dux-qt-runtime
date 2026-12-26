use super::*;
use dux_engine::class;
class! {
    pub STANDARD_PATHS "StandardPaths":dux_engine::builtin::QT_OBJECT,mod paths {
        kind: Kind::Singleton;
        methods{
            "displayName"=>|_,a|Ok(Value::str(NAMES.get(position(a,0)).copied().unwrap_or("")));
            "standardLocations"=>|o,a|Ok(Value::from(locations(o,a).iter().map(|p|url(p)).collect::<Vec<_>>()));
            "writableLocation"=>|o,a|Ok(locations(o,a).first().map_or_else(empty,|p|url(p)));
            "findExecutable"=>|o,a|Ok(executable(o,a));
            "locate"=>|o,a|Ok(locate(o,a).into_iter().next().unwrap_or_else(empty));
            "locateAll"=>|o,a|Ok(Value::from(locate(o,a)));
        }
        enums{
            "StandardLocation"{
                DesktopLocation=0,DocumentsLocation=1,FontsLocation=2,ApplicationsLocation=3,MusicLocation=4,
                MoviesLocation=5,PicturesLocation=6,TempLocation=7,HomeLocation=8,AppLocalDataLocation=9,
                CacheLocation=10,GenericDataLocation=11,RuntimeLocation=12,ConfigLocation=13,DownloadLocation=14,
                GenericCacheLocation=15,GenericConfigLocation=16,AppDataLocation=17,AppConfigLocation=18,
                PublicShareLocation=19,TemplatesLocation=20,StateLocation=21,GenericStateLocation=22
            }
            "LocateOptions"{LocateFile=0,LocateDirectory=1}
        }
    }
}
const NAMES: [&str; 23] = [
    "Desktop",
    "Documents",
    "Fonts",
    "Applications",
    "Music",
    "Movies",
    "Pictures",
    "Temporary Directory",
    "Home",
    "Application Data",
    "Cache",
    "Shared Data",
    "Runtime",
    "Configuration",
    "Downloads",
    "Shared Cache",
    "Shared Configuration",
    "Application Configuration",
    "Application Configuration",
    "Public",
    "Templates",
    "State",
    "Shared State",
];
fn empty() -> Value {
    Value::Url(Rc::default())
}
fn locations(o: &Obj, a: &[Value]) -> Vec<PathBuf> {
    config(o).locations(arg(a, 0).number() as i32)
}
impl LabsConfig {
    pub fn locations(&self, id: i32) -> Vec<PathBuf> {
        if cfg!(windows) {
            return self.locations_on_windows(id);
        }
        let home = PathBuf::from(self.var("HOME").or_else(|| self.var("USERPROFILE")).unwrap_or("/"));
        let mac = cfg!(target_os = "macos");
        let xdg = |name: &str, linux: &str, apple: &str| {
            if mac {
                home.join(apple)
            } else {
                self.var(name).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(linux))
            }
        };
        let data = xdg("XDG_DATA_HOME", ".local/share", "Library/Application Support");
        let cache = xdg("XDG_CACHE_HOME", ".cache", "Library/Caches");
        let conf = xdg("XDG_CONFIG_HOME", ".config", "Library/Preferences");
        let state = xdg("XDG_STATE_HOME", ".local/state", "Library/Preferences/State");
        let temp = PathBuf::from(self.var("TMPDIR").unwrap_or("/tmp"));
        let app = APPLICATION;
        let mut paths = Vec::new();
        let dirs = |key: &str, fallback: &str| {
            std::env::split_paths(self.var(key).unwrap_or(fallback)).filter(|p| p.is_absolute()).collect::<Vec<_>>()
        };
        let mut data_dirs = vec![data.clone()];
        data_dirs.extend(if mac {
            vec!["/Library/Application Support".into()]
        } else {
            dirs("XDG_DATA_DIRS", "/usr/local/share:/usr/share")
        });
        match id {
            0 | 1 | 4 | 5 | 6 | 14 | 19 | 20 => {
                let (name, folder) = match id {
                    0 => ("DESKTOP", "Desktop"),
                    1 => ("DOCUMENTS", "Documents"),
                    4 => ("MUSIC", "Music"),
                    5 => ("VIDEOS", if mac { "Movies" } else { "Videos" }),
                    6 => ("PICTURES", "Pictures"),
                    14 => ("DOWNLOAD", "Downloads"),
                    19 => ("PUBLICSHARE", "Public"),
                    _ => ("TEMPLATES", "Templates"),
                };
                let key = format!("XDG_{name}_DIR");
                let named = if mac { self.var(&key).map(str::to_owned) } else { user_folder(&conf, &key) };
                let named = named.map(|s| PathBuf::from(s.replace("$HOME", &home.to_string_lossy())));
                paths.push(named.filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(folder)))
            }
            2 if mac => {
                paths.extend([home.join("Library/Fonts"), "/Library/Fonts".into(), "/System/Library/Fonts".into()])
            }
            2 => paths.extend([data.join("fonts"), home.join(".fonts")]),
            3 if mac => paths.push("/Applications".into()),
            3 => paths.extend(data_dirs.iter().map(|p| p.join("applications"))),
            7 => paths.push(temp),
            8 => paths.push(home),
            9 | 17 => paths.extend(data_dirs.iter().map(|p| p.join(app))),
            10 => paths.push(cache.join(app)),
            11 => paths = data_dirs,
            12 => paths.push(
                self.var("XDG_RUNTIME_DIR")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| temp.join(format!("runtime-{}", self.var("USER").unwrap_or("user")))),
            ),
            13 | 16 | 18 => {
                paths.push(conf);
                paths.extend(if mac {
                    vec!["/Library/Preferences".into()]
                } else {
                    dirs("XDG_CONFIG_DIRS", "/etc/xdg")
                });
                if id == 18 {
                    for p in &mut paths {
                        p.push(app)
                    }
                }
            }
            15 => paths.push(cache),
            21 if mac => paths.push(conf.join(app).join("State")),
            21 => paths.push(state.join(app)),
            22 => paths.push(state),
            _ => {}
        }
        paths
    }
    /// As Qt's documentation lists them.
    fn locations_on_windows(&self, id: i32) -> Vec<PathBuf> {
        let var = |key: &str| self.var(key).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = var("USERPROFILE").or_else(|| var("HOME")).unwrap_or_else(|| "C:/".into());
        let local = var("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData/Local"));
        let roaming = var("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming"));
        let all_users = var("ProgramData").unwrap_or_else(|| "C:/ProgramData".into());
        let start = "Microsoft/Windows/Start Menu/Programs";
        let app = APPLICATION;
        let program = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.to_owned()));
        // Whoever installs an application may put its data beside it.
        let beside = |own: Option<&str>| {
            let data = program.iter().flat_map(|p| [p.clone(), p.join("data")]);
            data.chain(program.iter().zip(own).map(|(p, own)| p.join("data").join(own))).collect::<Vec<_>>()
        };
        match id {
            0 => vec![home.join("Desktop")],
            1 => vec![home.join("Documents")],
            2 => vec![var("SystemRoot").unwrap_or_else(|| "C:/Windows".into()).join("Fonts")],
            3 => vec![roaming.join(start), all_users.join(start)],
            4 => vec![home.join("Music")],
            5 => vec![home.join("Videos")],
            6 => vec![home.join("Pictures")],
            7 => vec![var("TMP").or_else(|| var("TEMP")).unwrap_or_else(|| local.join("Temp"))],
            8 | 12 => vec![home],
            9 => [vec![local.join(app), all_users.join(app)], beside(Some(app))].concat(),
            10 => vec![local.join(app).join("cache")],
            11 => [vec![local, all_users], beside(None)].concat(),
            13 | 18 => vec![local.join(app), all_users.join(app)],
            14 => vec![home.join("Downloads")],
            15 => vec![local.join("cache")],
            16 => vec![local, all_users],
            17 => [vec![roaming.join(app), all_users.join(app)], beside(Some(app))].concat(),
            19 => vec![var("PUBLIC").unwrap_or_else(|| "C:/Users/Public".into())],
            20 => vec![roaming.join("Microsoft/Windows/Templates")],
            21 => vec![local.join(app).join("State")],
            22 => vec![local],
            _ => vec![],
        }
    }
}
/// What the user's `user-dirs.dirs` has for a key.
fn user_folder(config: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(config.join("user-dirs.dirs")).ok()?;
    let value = text.lines().rev().find_map(|line| line.strip_prefix(key)?.strip_prefix('='))?;
    Some(value.trim_matches('"').to_owned())
}
fn locate(o: &Obj, a: &[Value]) -> Vec<Value> {
    let name = arg(a, 1).text();
    let dir = arg(a, 2).number() == 1.;
    locations(o, a)
        .into_iter()
        .map(|d| d.join(&*name))
        .filter(|p| if dir { p.is_dir() } else { p.is_file() })
        .map(|p| url(&p))
        .collect()
}
fn executable(o: &Obj, a: &[Value]) -> Value {
    let config = config(o);
    let name = arg(a, 0).text();
    let mut dirs: Vec<_> = array(o, &arg(a, 1)).iter().filter_map(|v| config.path(&v.text())).collect();
    if dirs.is_empty() {
        dirs.extend(std::env::split_paths(config.var("PATH").unwrap_or("")))
    }
    for d in dirs {
        let p = config.working_directory.join(d).join(&*name);
        if !p.is_file() {
            continue;
        }
        #[cfg(unix)]
        if rustix::fs::access(&p, rustix::fs::Access::EXEC_OK).is_err() {
            continue;
        }
        return url(&p);
    }
    empty()
}
pub fn register(e: &Engine) {
    e.register("QtCore", &["QtQml"], &[("StandardPaths", &STANDARD_PATHS)]);
    e.register("Qt.labs.platform", &[], &[("StandardPaths", &STANDARD_PATHS)])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supplied_paths() {
        let home = if cfg!(windows) { "C:/home/test" } else { "/home/test" };
        let c = LabsConfig::new(
            [("HOME", home), ("XDG_DATA_HOME", "/data"), ("XDG_CONFIG_DIRS", "/etc/a:/etc/b")],
            "/work",
        );
        assert_eq!(c.locations(8), [PathBuf::from(home)]);
        if cfg!(target_os = "linux") {
            assert_eq!(c.locations(17)[0], Path::new("/data/quickshell"));
            assert_eq!(c.locations(13)[2], Path::new("/etc/b"));
        }
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn user_folders_are_read_from_their_file() {
        let home = crate::tests::temp_dir("user-dirs");
        std::fs::create_dir(home.join(".config")).unwrap();
        let text = "# XDG_MUSIC_DIR=\"/no\"\nXDG_PICTURES_DIR=\"$HOME/Old\"\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\n\
            XDG_DOCUMENTS_DIR=/data/docs\nXDG_DESKTOP_DIR=\"$HOME\"\nXDG_VIDEOS_DIR=\"rel\"\n";
        std::fs::write(home.join(".config/user-dirs.dirs"), text).unwrap();
        let c = LabsConfig::new([("HOME", home.to_str().unwrap()), ("XDG_DOWNLOAD_DIR", "/exported")], "/");
        let expected = [(6, "Bilder"), (1, "/data/docs"), (0, ""), (4, "Music"), (5, "Videos"), (14, "Downloads")];
        for (id, folder) in expected {
            assert_eq!(c.locations(id), [home.join(folder)], "{id}");
        }
        std::fs::remove_dir_all(home).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn a_program_of_others_is_passed_over() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::tests::temp_dir("programs");
        for (folder, mode) in [("a", 0o011), ("b", 0o755)] {
            std::fs::create_dir(dir.join(folder)).unwrap();
            let tool = dir.join(folder).join("tool");
            std::fs::write(&tool, "").unwrap();
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        let root = std::fs::File::open(dir.join("a/tool")).is_ok();
        let path = std::env::join_paths([dir.join("a"), dir.join("b")]).unwrap();
        let c = LabsConfig::new([("PATH", path.to_str().unwrap())], "/");
        let o = crate::tests::create(
            "import QtQml\nimport QtCore\nQtObject { property url found: StandardPaths.findExecutable(\"tool\") }",
            c,
        );
        assert_eq!(o.get_named("found").unwrap().text(), url(&dir.join(if root { "a/tool" } else { "b/tool" })).text());
        o.destroy();
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn locations_of_windows() {
        let env = [
            ("USERPROFILE", r"C:\Users\a"),
            ("LOCALAPPDATA", r"D:\Local"),
            ("PROGRAMDATA", r"C:\All"),
            ("XDG_CONFIG_HOME", r"C:\xdg"),
            ("TMP", r"C:\Temp"),
        ];
        let c = LabsConfig::new(env, r"C:\work");
        let first = |id| c.locations(id)[0].to_string_lossy().replace('\\', "/");
        let known = [(3, "C:/Users/a/AppData/Roaming/Microsoft/Windows/Start Menu/Programs"), (5, "C:/Users/a/Videos")];
        let known = known.into_iter().chain([(7, "C:/Temp"), (9, "D:/Local/quickshell"), (12, "C:/Users/a")]);
        let known = known.chain([(10, "D:/Local/quickshell/cache"), (16, "D:/Local"), (22, "D:/Local")]);
        for (id, path) in known.chain([(17, "C:/Users/a/AppData/Roaming/quickshell"), (19, "C:/Users/Public")]) {
            assert_eq!(first(id), path, "{id}");
        }
        assert_eq!(c.locations(16)[1], Path::new(r"C:\All"));
        // QML gets URLs, which only a path with a drive has.
        assert!((0..23).all(|id| c.locations(id).iter().all(|p| !url(p).text().is_empty())));
    }
}
