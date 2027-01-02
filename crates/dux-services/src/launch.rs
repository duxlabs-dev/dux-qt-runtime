//! What comes before a config is run: finding it, and reading the options at its top.
//!
//! Ported from src/launch/launch.cpp and src/launch/command.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::env::Env;
use crate::instance::{InstanceInfo, instance_id};
use crate::log;
use crate::log::{Category, DEFAULT, Level, Logger};
use crate::paths::{DirOverrides, ShellPaths, path_id};
use crate::qt::path::{absolute, to_string};
use crate::qt::text::{quote, to_int};
use crate::qt::time::DateTime;

/// Which config a command is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigSelection {
    pub path: String,
    pub manifest: String,
    pub name: String,
}

/// Directories that may hold configs, the user's own first.
fn config_dirs(env: &Env) -> Vec<String> {
    let home = env.non_empty("XDG_CONFIG_HOME").map_or_else(|| to_string(&env.home().join(".config")), str::to_owned);
    let mut dirs = env.paths("XDG_CONFIG_DIRS");
    if dirs.is_empty() {
        dirs = env.generic_config_dirs();
    }
    std::iter::once(home).chain(dirs).map(|dir| dir + "/quickshell").collect()
}

fn find_named(name: &str, env: &Env, cwd: &Path) -> Option<String> {
    for dir in config_dirs(env) {
        let path = format!("{dir}/shell.qml");
        if cwd.join(&path).is_file() {
            // The directory is a config itself, so those below it don't count.
            if name == "default" {
                return Some(path);
            }
            continue;
        }
        let path = format!("{dir}/{name}/shell.qml");
        if cwd.join(&path).is_file() {
            return Some(path);
        }
    }
    None
}

/// The absolute path of a config. The logger is told why there is none.
pub fn locate_config(selection: &ConfigSelection, env: &Env, cwd: &Path, logger: &Logger) -> Option<String> {
    let critical = |message: String| logger.bare(Level::Critical, message);
    let mut path = selection.path.clone();
    if path.is_empty() {
        let mut manifest = selection.manifest.clone();
        if manifest.is_empty() {
            let default = env.app_config().join("manifest.conf");
            if default.is_file() {
                manifest = to_string(&default);
            }
        }
        if manifest.is_empty() {
            let name = if selection.name.is_empty() { "default" } else { &selection.name };
            let found = find_named(name, env, cwd);
            if found.is_none() {
                critical(if name == "default" {
                    "Could not find \"default\" config directory or shell.qml in any valid config path.".to_owned()
                } else {
                    format!("Could not find {} config directory in any valid config path.", quote(name))
                });
            }
            return found.map(|path| absolute(&path, cwd));
        }
        path = find_in_manifest(&manifest, selection, cwd, logger)?;
    }

    if cwd.join(&path).is_dir() {
        path = format!("{}/shell.qml", path.strip_suffix('/').unwrap_or(&path));
    }
    if !cwd.join(&path).is_file() {
        critical(format!("Could not open config file at {}", quote(&path)));
        return None;
    }
    Some(absolute(&path, cwd))
}

fn find_in_manifest(manifest: &str, selection: &ConfigSelection, cwd: &Path, logger: &Logger) -> Option<String> {
    log!(
        logger,
        DEFAULT,
        Warning,
        "Config manifests (manifest.conf) are deprecated and will be removed in a future release."
    );
    log!(logger, DEFAULT, Warning, "Consider using symlinks to a subfolder of quickshell's XDG config dirs.");
    let Ok(text) = std::fs::read(cwd.join(manifest)) else {
        let message = format!("Could not open manifest at path {}", quote(manifest));
        logger.bare(Level::Critical, message);
        return None;
    };
    for line in decode(&text).lines() {
        if line.trim().is_empty() || line.trim().starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('=').collect();
        let [name, path] = parts[..] else {
            let line = quote(line);
            log!(logger, DEFAULT, Critical, "Manifest line not in expected format 'name = relativepath': {line}");
            return None;
        };
        if name.trim() == selection.name {
            let dir = absolute(manifest, cwd);
            let dir = Path::new(&dir).parent().unwrap_or(Path::new("/"));
            return Some(to_string(&dir.join(path.trim())));
        }
    }
    let (name, manifest) = (quote(&selection.name), quote(manifest));
    logger.bare(Level::Critical, format!("Configuration {name} not found when searching manifest {manifest}"));
    None
}

fn decode(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned()
}

/// The `//@ pragma` lines at the top of a config.
fn pragma_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .take_while(|line| !line.starts_with("import"))
        .filter_map(|line| Some(line.strip_prefix("//@ pragma ")?.trim()))
}

/// Splits `NAME = value`.
fn split_variable(content: &str) -> Option<(String, String)> {
    let (name, value) = content.split_once('=')?;
    Some((name.trim().to_owned(), value.trim().to_owned()))
}

/// The options at the top of a config.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pragmas {
    pub render_control: bool,
    pub omarchy_load_patch: bool,
    pub respect_system_style: bool,
    pub drop_expensive_fonts: bool,
    /// Empty for the theme of the system.
    pub icon_theme: String,
    pub app_id: String,
    /// Empty for the id of the config's path.
    pub shell_id: String,
    pub dirs: DirOverrides,
    pub env: BTreeMap<String, String>,
    /// Variables that are only set if they aren't yet.
    pub default_env: BTreeMap<String, String>,
}

impl Pragmas {
    /// Reads the text of a config. Nothing if one of its pragmas is malformed, which the logger is told.
    pub fn parse(text: &str, env: &Env, logger: &Logger) -> Option<Self> {
        let variable = |name| env.get(name).unwrap_or("").to_owned();
        let mut pragmas =
            Self { icon_theme: variable("QS_ICON_THEME"), app_id: variable("QS_APP_ID"), ..Default::default() };
        for pragma in pragma_lines(text) {
            match pragma.split_once(' ') {
                Some((kind @ ("Env" | "DefaultEnv"), content)) => {
                    let Some((name, value)) = split_variable(content) else {
                        let pragma = quote(pragma);
                        log!(logger, DEFAULT, Critical, "Env pragma {pragma} not in the form 'VAR = VALUE'");
                        return None;
                    };
                    let env = if kind == "Env" { &mut pragmas.env } else { &mut pragmas.default_env };
                    env.insert(name, value);
                }
                // As the C++ program, without trimming.
                Some(("IconTheme", value)) => pragmas.icon_theme = value.to_owned(),
                Some(("AppId", value)) => pragmas.app_id = value.trim().to_owned(),
                Some(("ShellId", value)) => pragmas.shell_id = value.trim().to_owned(),
                Some(("DataDir", value)) => pragmas.dirs.data = value.trim().to_owned(),
                Some(("StateDir", value)) => pragmas.dirs.state = value.trim().to_owned(),
                Some(("CacheDir", value)) => pragmas.dirs.cache = value.trim().to_owned(),
                _ => match pragma {
                    "RenderControl" => pragmas.render_control = true,
                    "OmarchyLoadPatch" => pragmas.omarchy_load_patch = true,
                    "RespectSystemStyle" => pragmas.respect_system_style = true,
                    "DropExpensiveFonts" => pragmas.drop_expensive_fonts = true,
                    // Accepted without effect.
                    "UseQApplication" | "NativeTextRendering" | "IgnoreSystemSettings" | "DiskCache" => {}
                    _ => log!(logger, DEFAULT, Warning, "Unrecognized pragma {}", quote(pragma)),
                },
            }
        }
        Some(pragmas)
    }

    /// What to change in the environment of the process before the config runs, in this order.
    pub fn env_changes(&self, env: &Env) -> Vec<EnvChange> {
        let set = |(name, value): (&String, &String)| EnvChange::Set(name.clone(), value.clone());
        let mut changes = Vec::new();
        if !self.respect_system_style {
            changes.push(EnvChange::Unset("QT_STYLE_OVERRIDE".to_owned()));
            changes.push(EnvChange::Set("QT_QUICK_CONTROLS_STYLE".to_owned(), "Fusion".to_owned()));
        }
        changes.extend(self.default_env.iter().filter(|(name, _)| !env.is_set(name)).map(set));
        changes.extend(self.env.iter().map(set));
        changes
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvChange {
    Set(String, String),
    Unset(String),
}

pub fn apply(changes: &[EnvChange], env: &Env) -> Env {
    changes.iter().fold(env.clone(), |env, change| match change {
        EnvChange::Set(name, value) => env.with(name, value),
        EnvChange::Unset(name) => env.without(name),
    })
}

/// A config that is ready to run.
pub struct Launch {
    pub config_path: String,
    pub path_id: String,
    /// With the switches of the environment applied, and all ids filled in.
    pub pragmas: Pragmas,
    /// The directories of the new instance. Others can find it from here on.
    pub paths: ShellPaths,
    /// What the config changes. Changing the variables of a running process takes `unsafe`, so hand [`env`](Self::env)
    /// to whatever reads them, and to every program that is started.
    pub env_changes: Vec<EnvChange>,
    /// The environment once they are.
    pub env: Env,
}

impl Launch {
    /// Reads the config and creates the instance's directories. Nothing if it can't run, which the logger is told.
    pub fn prepare(config_path: &str, launch_time: DateTime, env: &Env, logger: &Logger) -> Option<Self> {
        Self::prepare_with_source(config_path, launch_time, env, logger, (&DEFAULT, Level::Info), |_| {})
    }

    /// Lets the host start work from the root document before setting up the instance, and choose how it is logged that
    /// it does.
    pub fn prepare_with_source(
        config_path: &str,
        launch_time: DateTime,
        env: &Env,
        logger: &Logger,
        (category, level): (&Category, Level),
        read: impl FnOnce(&str),
    ) -> Option<Self> {
        logger.log(category, level, format!("Launching config: {}", quote(config_path)));
        let Ok(text) = std::fs::read(config_path) else {
            log!(logger, DEFAULT, Critical, "Could not open config file {}", quote(config_path));
            return None;
        };
        let text = decode(&text);
        read(&text);
        let mut pragmas = Pragmas::parse(&text, env, logger)?;

        let path_id = path_id(config_path);
        if pragmas.shell_id.is_empty() {
            pragmas.shell_id.clone_from(&path_id);
        }
        if pragmas.app_id.is_empty() {
            "org.quickshell".clone_into(&mut pragmas.app_id);
        }
        logger.log(category, level, format!("Shell ID: {} Path ID {path_id}", quote(&pragmas.shell_id)));

        let pid = std::process::id();
        let instance = InstanceInfo {
            instance_id: instance_id(pid, launch_time),
            config_path: config_path.to_owned(),
            shell_id: pragmas.shell_id.clone(),
            app_id: pragmas.app_id.clone(),
            launch_time,
            pid: pid as i32,
            display: env.display_connection(),
        };
        let paths = ShellPaths::new(env, instance, path_id.clone(), pragmas.dirs.clone(), logger);
        paths.link_run_dir();
        paths.link_path_dir();

        let mut env_changes = pragmas.env_changes(env);
        let mut env = apply(&env_changes, env);
        pragmas.drop_expensive_fonts |= env.get("QS_DROP_EXPENSIVE_FONTS").and_then(to_int) == Some(1);
        pragmas.render_control &= !env.is_set("QS_DISABLE_RENDER_CONTROL");

        if pragmas.drop_expensive_fonts
            && let Some(path) = write_font_filter(&paths, &env, logger)
        {
            env = env.with("FONTCONFIG_FILE", &path);
            env_changes.push(EnvChange::Set("FONTCONFIG_FILE".to_owned(), path));
        }
        Some(Self { config_path: config_path.to_owned(), path_id, pragmas, paths, env_changes, env })
    }
}

/// Writes a fontconfig file that leaves out compressed web fonts, which take long to load.
fn write_font_filter(paths: &ShellPaths, env: &Env, logger: &Logger) -> Option<String> {
    let Some(dir) = paths.instance_run_dir() else {
        log!(logger, DEFAULT, Critical, "Could not create fontconfig filter: instance run directory unavailable");
        return None;
    };
    let base = env.non_empty("FONTCONFIG_FILE").unwrap_or("/etc/fonts/fonts.conf");
    let base = base.replace('&', "&amp;").replace('<', "&lt;");
    let reject = |kind: &str| {
        format!(
            "\t\t\t<pattern>\n\t\t\t\t<patelt name=\"fontwrapper\">\n\t\t\t\t\t<string>{kind}</string>\n\
             \t\t\t\t</patelt>\n\t\t\t</pattern>\n"
        )
    };
    let text = format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"urn:fontconfig:fonts.dtd\">\n<fontconfig>\n\
         \t<include ignore_missing=\"no\">{base}</include>\n\t<selectfont>\n\t\t<rejectfont>\n{}{}\
         \t\t</rejectfont>\n\t</selectfont>\n</fontconfig>\n",
        reject("woff"),
        reject("woff2")
    );
    let path = to_string(&dir.join("fonts-override.conf"));
    if std::fs::write(&path, text).is_err() {
        log!(logger, DEFAULT, Critical, "Could not write fontconfig filter to {}", quote(&path));
        return None;
    }
    Some(path)
}

/// Where some programs put icons that belong to no theme, for the icon lookup to fall back to.
pub fn pixmap_dirs(env: &Env) -> Vec<PathBuf> {
    let dirs = match env.get("XDG_DATA_DIRS") {
        Some(_) => env.paths("XDG_DATA_DIRS"),
        None => vec!["/usr/local/share".to_owned(), "/usr/share".to_owned()],
    };
    let mut found: Vec<PathBuf> = Vec::new();
    for dir in dirs.iter().map(|d| Path::new(d).join("pixmaps")) {
        if !found.contains(&dir) {
            found.push(dir);
        }
    }
    found
}

/// What `qs tooling` needs to know of a config to see it as a running instance does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolingHeader {
    pub shell_id: String,
    pub env_changes: Vec<EnvChange>,
}

impl ToolingHeader {
    pub fn read(config_path: &str, env: &Env, logger: &Logger) -> Option<Self> {
        let Ok(text) = std::fs::read(config_path) else {
            logger.bare(Level::Critical, format!("Could not open config file {}", quote(config_path)));
            return None;
        };
        let mut shell_id = path_id(config_path);
        let (mut always, mut default) = (BTreeMap::new(), BTreeMap::new());
        for pragma in pragma_lines(&decode(&text)) {
            match pragma.split_once(' ') {
                Some(("ShellId", id)) => id.trim().clone_into(&mut shell_id),
                Some((kind @ ("Env" | "DefaultEnv"), content)) => {
                    let Some((name, value)) = split_variable(content) else {
                        let message = format!("Env pragma {} not in the form 'VAR = VALUE'", quote(pragma));
                        logger.bare(Level::Critical, message);
                        return None;
                    };
                    if kind == "Env" { &mut always } else { &mut default }.insert(name, value);
                }
                _ => {}
            }
        }
        let default = default.into_iter().filter(|(name, _)| !env.is_set(name));
        let env_changes = default.chain(always).map(|(name, value)| EnvChange::Set(name, value)).collect();
        Some(Self { shell_id, env_changes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::Os;

    fn parse(text: &str) -> Option<Pragmas> {
        Pragmas::parse(text, &Env::from_iter([("QS_APP_ID", "from.env"), ("TAKEN", "1")]), &Logger::default())
    }

    #[test]
    fn pragmas_end_at_the_first_import() {
        let pragmas = parse(
            "//@ pragma RenderControl\r\n  //@ pragma ShellId  mine \n// a comment\n\
             //@ pragma Env A = b = c\n//@ pragma DefaultEnv TAKEN=2\n//@ pragma DefaultEnv FREE=3\n\
             //@ pragma IconTheme Papirus\n//@ pragma DataDir $BASE/x\nimport QtQuick\n//@ pragma DropExpensiveFonts\n",
        )
        .unwrap();
        assert!(pragmas.render_control && !pragmas.drop_expensive_fonts);
        assert_eq!(pragmas.shell_id, "mine");
        assert_eq!(pragmas.app_id, "from.env");
        assert_eq!(pragmas.icon_theme, "Papirus");
        assert_eq!(pragmas.dirs.data, "$BASE/x");
        let set = |name: &str, value: &str| EnvChange::Set(name.into(), value.into());
        assert_eq!(
            pragmas.env_changes(&Env::from_iter([("TAKEN", "1")])),
            [
                EnvChange::Unset("QT_STYLE_OVERRIDE".into()),
                set("QT_QUICK_CONTROLS_STYLE", "Fusion"),
                set("FREE", "3"),
                set("A", "b = c"),
            ]
        );
    }

    #[test]
    fn a_malformed_variable_is_an_error() {
        assert_eq!(parse("//@ pragma Env NOPE\n"), None);
        assert!(parse("//@ pragma Unknown thing\n").is_some());
    }

    #[test]
    fn pixmaps_are_listed_once() {
        let of = |dirs: &str, os| pixmap_dirs(&Env::on(&[("XDG_DATA_DIRS", dirs)], os));
        assert_eq!(of("/a::/b:/a", Os::Xdg), [Path::new("/a/pixmaps"), Path::new("/b/pixmaps")]);
        assert_eq!(of(r"C:\a;D:\b", Os::Windows), [r"C:\a", r"D:\b"].map(|dir| Path::new(dir).join("pixmaps")));
        assert_eq!(pixmap_dirs(&Env::default()).len(), 2);
    }

    #[test]
    fn configs_of_macos_may_be_in_its_preferences() {
        let env = Env::on(&[("HOME", "/Users/me")], Os::MacOs);
        let dirs = ["/Users/me/.config", "/Users/me/Library/Preferences", "/Library/Preferences"];
        assert_eq!(config_dirs(&env), dirs.map(|dir| format!("{dir}/quickshell")));
    }
}
