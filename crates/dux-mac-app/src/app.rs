//! What differs from app to app. `cargo xtask bundle` puts the app's `app.json` into the bundle.

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    /// In use by xtask.
    #[serde(rename = "name")]
    _name: String,
    /// Also of a bundle for trying, whose own identifier is another one.
    pub id: String,
    /// In use by xtask.
    #[serde(rename = "program")]
    _program: String,
    pub daemon: Program,
    /// In use by xtask.
    #[serde(rename = "bundle")]
    _bundle: serde::de::IgnoredAny,
    pub open_file: OpenFile,
    /// What to ask the daemon after a sleep.
    pub after_wake: Option<String>,
    /// The file among the daemon's settings that has the zoom.
    pub scale_in: Option<String>,
    /// The file the daemon writes when it wants the app to start anew.
    pub restart_sign: Option<String>,
    pub login_item: bool,
    pub notifications: bool,
    /// Whether it wants to know about disks, and what opens which files.
    pub file_manager: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    pub program: String,
    /// The name of its folders and sockets.
    pub folder: String,
    /// What the names of its environment variables start with.
    pub variables: String,
}

/// How the daemon takes a file that macOS opens with the app.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenFile {
    pub method: String,
    pub with: With,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum With {
    Contents,
    Path,
}

impl App {
    pub fn parse(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| format!("app.json: {e}"))
    }

    pub fn variable(&self, name: &str) -> String {
        format!("{}_{name}", self.daemon.variables)
    }

    /// In the bundle's Contents/Library/LaunchAgents.
    pub fn login_plist(&self) -> String {
        format!("{}.login.plist", self.id)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn calendar() -> App {
        App::parse(include_str!("../../../xtask/apps/calendar/app.json")).unwrap()
    }

    pub fn files() -> App {
        App::parse(include_str!("../../../xtask/apps/files/app.json")).unwrap()
    }

    #[test]
    fn what_the_bundles_say() {
        let (calendar, files) = (calendar(), files());
        assert_eq!(calendar.variable("SOCKET"), "DANKCAL_SOCKET");
        assert_eq!((calendar.open_file.with, files.open_file.with), (With::Contents, With::Path));
        assert!(files.file_manager && !files.login_item);
        let unknown = include_str!("../../../xtask/apps/files/app.json").replacen('{', "{\"x\":1,", 1);
        assert!(App::parse(&unknown).unwrap_err().contains("unknown field `x`"));
    }
}
