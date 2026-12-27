//! Where the app is and where it keeps its things.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::app::App;

pub struct Bundle(PathBuf);

impl Bundle {
    /// From the program's own path, `<bundle>/Contents/MacOS/<program>`.
    pub fn of(program: &Path) -> Option<Self> {
        let contents = program.parent()?.parent()?;
        (contents.file_name()? == "Contents" && contents.join("Info.plist").is_file())
            .then(|| contents.parent().map(|root| Self(root.to_owned())))?
    }

    pub fn at(root: PathBuf) -> Self {
        Self(root)
    }

    pub fn root(&self) -> &Path {
        &self.0
    }

    pub fn programs(&self) -> PathBuf {
        self.0.join("Contents/MacOS")
    }

    pub fn app(&self) -> Result<App, String> {
        let path = self.resources().join("app.json");
        App::parse(&fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?)
    }

    pub fn resources(&self) -> PathBuf {
        self.0.join("Contents/Resources")
    }

    pub fn qml(&self) -> PathBuf {
        self.resources().join("qml")
    }

    /// The one that is there: another runtime may take ours' place to compare.
    pub fn runtime(&self) -> PathBuf {
        let folder = self.0.join("Contents/Frameworks");
        let named = |name| Some(folder.join(name)).filter(|p| p.is_file());
        named("libdux-qt-runtime.0.dylib").unwrap_or_else(|| folder.join("libdux_qt_runtime.dylib"))
    }
}

/// The folders of one user of the app. All have the daemon's name below them.
#[derive(Debug, PartialEq)]
pub struct Places {
    pub data: PathBuf,
    pub cache: PathBuf,
    /// The runtime's own cache.
    pub units: PathBuf,
    /// What the app writes for the daemon to find, as a system's packages would.
    pub share: PathBuf,
    /// For sockets, whose paths can't be longer than 103 bytes.
    pub run: PathBuf,
    pub logs: PathBuf,
    /// The home folder of a profile, which has nothing of the user's.
    pub home: Option<PathBuf>,
}

impl Places {
    pub fn of_user(home: &Path, temporary: &Path, id: &str) -> Self {
        let library = home.join("Library");
        Self {
            data: library.join("Application Support").join(id),
            cache: library.join("Caches"),
            units: library.join("Caches").join(id),
            share: library.join("Caches").join(id).join("share"),
            run: temporary.to_owned(),
            logs: library.join("Logs").join(id),
            home: None,
        }
    }

    pub fn of_profile(profile: &Path) -> Self {
        let home = profile.join("home");
        Self {
            data: profile.join("data"),
            cache: home.join("Library/Caches"),
            units: home.join("Library/Caches/units"),
            share: home.join("Library/Caches/units/share"),
            run: profile.join("run"),
            logs: profile.join("logs"),
            home: Some(home),
        }
    }

    pub fn create(&self, app: &App) -> io::Result<()> {
        for folder in [&self.cache, &self.units, &self.logs].into_iter().chain(&self.home) {
            fs::create_dir_all(folder)?;
        }
        for own in [&self.data, &self.run] {
            if !own.is_dir() {
                fs::create_dir_all(own)?;
                fs::set_permissions(own, fs::Permissions::from_mode(0o700))?;
            }
        }
        let socket = self.socket(app, 99_999);
        if socket.as_os_str().len() > 103 {
            return Err(io::Error::other(format!("{} is too long a path for sockets", self.run.display())));
        }
        Ok(())
    }

    /// The daemon writes this when it is to start at login, as for a desktop on Linux.
    pub fn autostart(&self, app: &App) -> PathBuf {
        self.data.join("autostart").join(format!("{}.desktop", app.id))
    }

    /// The daemon's own folder.
    pub fn of_daemon(&self, app: &App) -> PathBuf {
        self.data.join(&app.daemon.folder)
    }

    pub fn socket(&self, app: &App, daemon: u32) -> PathBuf {
        self.run.join(format!("{}-{daemon}.sock", app.daemon.folder))
    }

    /// For the daemon and the UI alike, so that both find the same files.
    pub fn environment(&self, bundle: &Bundle, app: &App) -> Vec<(String, OsString)> {
        let before = |first: PathBuf, then: OsString| {
            let mut all = first.into_os_string();
            all.push(":");
            all.push(then);
            all
        };
        let path = std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into());
        let share = before(self.share.clone(), bundle.resources().join("share").into());
        let mut all: Vec<(String, OsString)> = [
            ("PATH", before(bundle.programs(), path)),
            ("XDG_CONFIG_HOME", self.data.clone().into()),
            ("XDG_DATA_HOME", self.data.clone().into()),
            ("XDG_STATE_HOME", self.data.clone().into()),
            ("XDG_CACHE_HOME", self.cache.clone().into()),
            ("XDG_RUNTIME_DIR", self.run.clone().into()),
            ("XDG_DATA_DIRS", share.clone()),
            ("XDG_CONFIG_DIRS", share),
            ("DUX_CACHE_DIR", self.units.clone().into()),
            ("DUX_QML_PACKAGE", bundle.resources().join("qml-cache").into()),
            ("QS_APP_ID", app.id.clone().into()),
        ]
        .map(|(name, value)| (name.to_owned(), value))
        .into();
        all.push((app.variable("SHELL_DIR"), bundle.qml().into()));
        all.push((app.variable("DISABLE_HOT_RELOAD"), "1".into()));
        all.extend(self.home.iter().map(|home| ("HOME".to_owned(), home.clone().into())));
        if let Some(home) = self.home.clone().or_else(std::env::home_dir).filter(|_| app.file_manager) {
            all.extend(USER_FOLDERS.map(|(name, folder)| (format!("XDG_{name}_DIR"), home.join(folder).into())));
        }
        all
    }
}

/// Linux has a file for these. On macOS the names on disk are the same in every language.
const USER_FOLDERS: [(&str, &str); 7] = [
    ("DESKTOP", "Desktop"),
    ("DOCUMENTS", "Documents"),
    ("DOWNLOAD", "Downloads"),
    ("MUSIC", "Music"),
    ("PICTURES", "Pictures"),
    ("PUBLICSHARE", "Public"),
    ("VIDEOS", "Movies"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{calendar, files};

    #[test]
    fn a_bundle_is_found_from_its_program() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("A b.app/Contents/MacOS/program");
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        assert!(Bundle::of(&program).is_none());
        fs::write(dir.path().join("A b.app/Contents/Info.plist"), "").unwrap();
        assert_eq!(Bundle::of(&program).unwrap().root(), dir.path().join("A b.app"));
        assert!(Bundle::of(Path::new("/usr/bin/program")).is_none());
    }

    #[test]
    fn a_profile_touches_nothing_of_the_users() {
        let profile = Path::new("/tmp/p");
        let Places { data, cache, units, share, run, logs, home } = Places::of_profile(profile);
        for path in
            [Some(data), Some(cache), Some(units), Some(share), Some(run), Some(logs), home].into_iter().flatten()
        {
            assert!(path.starts_with(profile), "{path:?}");
        }
    }

    #[test]
    fn private_folders_and_short_sockets() {
        let dir = tempfile::tempdir().unwrap();
        let places = Places::of_profile(dir.path());
        places.create(&files()).unwrap();
        assert_eq!(fs::metadata(&places.data).unwrap().permissions().mode() & 0o777, 0o700);
        let long = Places::of_profile(&dir.path().join("long/".repeat(20)));
        assert!(long.create(&files()).unwrap_err().to_string().contains("too long"));
    }

    #[test]
    fn each_app_gets_its_own_variables() {
        let (places, bundle) = (Places::of_profile(Path::new("/tmp/p")), Bundle::at("/A.app".into()));
        let get = |app: &App, name: &str| {
            places.environment(&bundle, app).into_iter().find(|(n, _)| n == name).map(|(_, v)| v.into_string().unwrap())
        };
        assert_eq!(get(&calendar(), "DANKCAL_SHELL_DIR").unwrap(), "/A.app/Contents/Resources/qml");
        assert_eq!(get(&calendar(), "XDG_VIDEOS_DIR"), None);
        assert_eq!(get(&files(), "XDG_VIDEOS_DIR").unwrap(), "/tmp/p/home/Movies");
        assert_eq!(places.socket(&files(), 7), Path::new("/tmp/p/run/dfiles-7.sock"));
    }
}
