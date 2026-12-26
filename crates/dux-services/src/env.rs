//! The environment a service was started with, and the standard directories it leads to.
//!
//! A snapshot, because launching a config changes the process's own variables afterwards.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::io::Io;

/// The application name every per-application directory ends in.
const APP: &str = "quickshell";

/// Whose rules for directories and variables hold. A value, so that all of them can be tested anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Os {
    /// Linux and the BSDs.
    Xdg,
    MacOs,
    Windows,
}

impl Default for Os {
    fn default() -> Self {
        match () {
            () if cfg!(windows) => Self::Windows,
            () if cfg!(target_os = "macos") => Self::MacOs,
            () => Self::Xdg,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Env {
    vars: Arc<BTreeMap<String, String>>,
    os: Os,
    io: Io,
}

impl<K: Into<String>, V: Into<String>> FromIterator<(K, V)> for Env {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(vars: I) -> Self {
        let os = Os::default();
        Self {
            vars: Arc::new(vars.into_iter().map(|(k, v)| (os.key(&k.into()), v.into())).collect()),
            os,
            io: Io::default(),
        }
    }
}

impl Os {
    fn key(self, name: &str) -> String {
        // Windows ignores the case of variable names.
        if self == Self::Windows { name.to_uppercase() } else { name.to_owned() }
    }
}

impl Env {
    pub fn current() -> Self {
        std::env::vars_os().map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned())).collect()
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.vars.get(&self.os.key(name)).map(String::as_str)
    }

    /// The value of a variable that is set and not empty.
    pub fn non_empty(&self, name: &str) -> Option<&str> {
        self.get(name).filter(|v| !v.is_empty())
    }

    pub fn is_set(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.vars.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    /// The same environment with one more variable.
    pub fn with(&self, name: &str, value: &str) -> Self {
        let mut vars = (*self.vars).clone();
        vars.insert(self.os.key(name), value.to_owned());
        Self { vars: Arc::new(vars), ..self.clone() }
    }

    /// The same environment without a variable.
    pub fn without(&self, name: &str) -> Self {
        let mut vars = (*self.vars).clone();
        vars.remove(&self.os.key(name));
        Self { vars: Arc::new(vars), ..self.clone() }
    }

    #[cfg(test)]
    pub(crate) fn on(vars: &[(&str, &str)], os: Os) -> Self {
        Self { vars: Arc::new(vars.iter().map(|(k, v)| (os.key(k), (*v).to_owned())).collect()), os, io: Io::default() }
    }

    /// Where everything started with this environment and its copies waits.
    pub fn io(&self) -> &Io {
        &self.io
    }

    /// A list of paths split at the platform's separator, without empty ones.
    pub fn paths(&self, name: &str) -> Vec<String> {
        let separator = if self.os == Os::Windows { ';' } else { ':' };
        self.get(name).unwrap_or("").split(separator).filter(|p| !p.is_empty()).map(str::to_owned).collect()
    }

    /// The directories of XDG_DATA_DIRS, or its default if it names none.
    pub fn data_dirs(&self) -> Vec<String> {
        let dirs = self.paths("XDG_DATA_DIRS");
        if dirs.iter().all(|d| d.trim().is_empty()) {
            return vec!["/usr/local/share".into(), "/usr/share".into()];
        }
        dirs
    }

    pub fn home(&self) -> PathBuf {
        let home = if self.os == Os::Windows { self.non_empty("USERPROFILE") } else { self.non_empty("HOME") };
        home.map_or_else(|| PathBuf::from("/"), PathBuf::from)
    }

    fn xdg(&self, name: &str, fallback: &str) -> PathBuf {
        // The specification has relative paths ignored.
        match self.non_empty(name).filter(|p| p.starts_with('/')) {
            Some(path) => path.into(),
            None => self.home().join(fallback),
        }
    }

    fn local_app_data(&self) -> PathBuf {
        self.non_empty("LOCALAPPDATA").map_or_else(|| self.home().join("AppData/Local"), PathBuf::from)
    }

    /// `QStandardPaths::GenericDataLocation`
    pub fn data_home(&self) -> PathBuf {
        match self.os {
            Os::Windows => self.local_app_data(),
            Os::MacOs => self.home().join("Library/Application Support"),
            Os::Xdg => self.xdg("XDG_DATA_HOME", ".local/share"),
        }
    }

    /// `QStandardPaths::AppDataLocation`
    pub fn app_data(&self) -> PathBuf {
        if self.os == Os::Windows {
            let roaming = self.non_empty("APPDATA").map_or_else(|| self.home().join("AppData/Roaming"), PathBuf::from);
            return roaming.join(APP);
        }
        self.data_home().join(APP)
    }

    /// `QStandardPaths::GenericStateLocation`
    pub fn state_home(&self) -> PathBuf {
        match self.os {
            Os::Windows => self.local_app_data().join("State"),
            Os::MacOs => self.home().join("Library/Preferences/State"),
            Os::Xdg => self.xdg("XDG_STATE_HOME", ".local/state"),
        }
    }

    /// `QStandardPaths::StateLocation`
    pub fn app_state(&self) -> PathBuf {
        match self.os {
            Os::Windows => self.local_app_data().join(APP).join("State"),
            Os::MacOs => self.home().join("Library/Preferences").join(APP).join("State"),
            Os::Xdg => self.state_home().join(APP),
        }
    }

    /// `QStandardPaths::GenericCacheLocation`
    pub fn cache_home(&self) -> PathBuf {
        match self.os {
            Os::Windows => self.local_app_data().join("cache"),
            Os::MacOs => self.home().join("Library/Caches"),
            Os::Xdg => self.xdg("XDG_CACHE_HOME", ".cache"),
        }
    }

    /// `QStandardPaths::CacheLocation`
    ///
    /// `DUX_CACHE_DIR` is the folder of a program that carries this library, as each has one of its own on macOS.
    pub fn app_cache(&self) -> PathBuf {
        if let Some(own) = self.non_empty("DUX_CACHE_DIR").map(PathBuf::from).filter(|p| p.is_absolute()) {
            return own;
        }
        if self.os == Os::Windows {
            return self.local_app_data().join(APP).join("cache");
        }
        self.cache_home().join(APP)
    }

    /// `QStandardPaths::AppConfigLocation`
    pub fn app_config(&self) -> PathBuf {
        match self.os {
            Os::Windows => self.local_app_data().join(APP),
            Os::MacOs => self.home().join("Library/Preferences").join(APP),
            Os::Xdg => self.xdg("XDG_CONFIG_HOME", ".config").join(APP),
        }
    }

    /// `QStandardPaths::standardLocations(GenericConfigLocation)`, but without XDG_CONFIG_HOME.
    pub fn generic_config_dirs(&self) -> Vec<String> {
        let dirs = match self.os {
            Os::Windows => vec![
                self.local_app_data(),
                self.non_empty("PROGRAMDATA").map_or_else(|| "C:/ProgramData".into(), PathBuf::from),
            ],
            Os::MacOs => {
                vec![self.home().join("Library/Preferences"), "/Library/Preferences".into()]
            }
            Os::Xdg => vec!["/etc/xdg".into()],
        };
        dirs.iter().map(|d| crate::qt::path::to_string(d)).collect()
    }

    /// The display server this environment connects to, which instances are told apart by.
    pub fn display_connection(&self) -> String {
        // Doesn't have to match the platform the windows end up on, but nearly always does.
        match (self.non_empty("WAYLAND_DISPLAY"), self.non_empty("DISPLAY")) {
            (Some(wayland), _) => format!("wayland/{wayland}"),
            (None, Some(x11)) => format!("x11/{x11}"),
            (None, None) => "unk".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_prefers_wayland() {
        let env = Env::from_iter([("WAYLAND_DISPLAY", "wayland-1"), ("DISPLAY", ":0")]);
        assert_eq!(env.display_connection(), "wayland/wayland-1");
        assert_eq!(Env::from_iter([("WAYLAND_DISPLAY", ""), ("DISPLAY", ":0")]).display_connection(), "x11/:0");
        assert_eq!(Env::default().display_connection(), "unk");
    }

    #[test]
    fn directories_follow_xdg() {
        let vars = [("HOME", "/home/me"), ("XDG_STATE_HOME", "/state"), ("XDG_CACHE_HOME", "relative")];
        let env = Env::on(&vars, Os::Xdg);
        assert_eq!(env.app_data(), PathBuf::from("/home/me/.local/share/quickshell"));
        assert_eq!(env.app_state(), PathBuf::from("/state/quickshell"));
        assert_eq!(env.app_cache(), PathBuf::from("/home/me/.cache/quickshell"));
    }

    #[test]
    fn directories_of_macos() {
        // Qt looks at no XDG variables there.
        let env =
            Env::on(&[("HOME", "/Users/me"), ("XDG_DATA_HOME", "/data"), ("XDG_CACHE_HOME", "/cache")], Os::MacOs);
        assert_eq!(env.data_home(), PathBuf::from("/Users/me/Library/Application Support"));
        assert_eq!(env.app_data(), PathBuf::from("/Users/me/Library/Application Support/quickshell"));
        assert_eq!(env.app_cache(), PathBuf::from("/Users/me/Library/Caches/quickshell"));
        // Only a path of the system it runs on counts as absolute.
        let own = if cfg!(windows) { "C:/own" } else { "/own" };
        for (set, cache) in [(own, own), ("own", "/Users/me/Library/Caches/quickshell")] {
            let env = Env::on(&[("HOME", "/Users/me"), ("DUX_CACHE_DIR", set)], Os::MacOs);
            assert_eq!(env.app_cache(), PathBuf::from(cache));
        }
        assert_eq!(env.app_config(), PathBuf::from("/Users/me/Library/Preferences/quickshell"));
        assert_eq!(env.app_state(), PathBuf::from("/Users/me/Library/Preferences/quickshell/State"));
        assert_eq!(env.generic_config_dirs(), ["/Users/me/Library/Preferences", "/Library/Preferences"]);
    }

    #[test]
    fn directories_of_windows() {
        let env = Env::on(&[("UserProfile", "C:/Users/me"), ("AppData", "C:/Roaming")], Os::Windows);
        assert_eq!(env.get("USERPROFILE"), env.get("userprofile"));
        assert_eq!(env.app_data(), PathBuf::from("C:/Roaming/quickshell"));
        assert_eq!(env.app_cache(), PathBuf::from("C:/Users/me/AppData/Local/quickshell/cache"));
        assert_eq!(env.with("Path", "a;;b").paths("PATH"), ["a", "b"]);
    }
}
