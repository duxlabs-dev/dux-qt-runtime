//! QtCore and Qt.labs QML modules. The runtime supplies the launch environment per engine.
mod folder;
mod paths;
mod permissions;
mod selection;
mod settings;
mod synchronizer;
mod system;
mod table;

use dux_engine::{Engine, Obj, Ty, Value, coerce::arg};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use url::Url;

/// Watches what is directly in a folder until the result is dropped, or gives nothing if it can't.
pub type WatchFolder = Rc<dyn Fn(&Path, Box<dyn Fn() + Send + Sync>) -> Option<Box<dyn std::any::Any>>>;

const APPLICATION: &str = "quickshell";

/// Provide before creating QML objects.
/// Without a config the engine uses no process environment or default settings file.
#[derive(Clone)]
pub struct LabsConfig {
    /// Without it, folder models don't notice changes.
    pub watch: Option<WatchFolder>,
    pub env: BTreeMap<String, String>,
    pub working_directory: PathBuf,
}
impl LabsConfig {
    pub fn new<K: Into<String>, V: Into<String>>(
        env: impl IntoIterator<Item = (K, V)>,
        cwd: impl Into<PathBuf>,
    ) -> Self {
        Self {
            watch: None,
            env: env.into_iter().map(|(k, v)| (k.into(), v.into())).collect(),
            working_directory: cwd.into(),
        }
    }
    fn var(&self, key: &str) -> Option<&str> {
        // Windows takes "ProgramData" and "PROGRAMDATA" for the same.
        let same = || self.env.iter().find(|(k, _)| cfg!(windows) && k.eq_ignore_ascii_case(key)).map(|(_, v)| v);
        self.env.get(key).or_else(same).map(String::as_str).filter(|v| !v.is_empty())
    }
    fn path(&self, s: &str) -> Option<PathBuf> {
        if s.is_empty() {
            return None;
        }
        if Path::new(s).is_absolute() {
            return Some(s.into());
        }
        match Url::parse(s) {
            Ok(url) => url.to_file_path().ok(),
            Err(_) => Some(self.working_directory.join(s)),
        }
    }
}
impl Default for LabsConfig {
    fn default() -> Self {
        Self::new(std::iter::empty::<(String, String)>(), "/")
    }
}
fn config(o: &Obj) -> Rc<LabsConfig> {
    o.engine().provided_or(LabsConfig::default)
}
fn url(p: &Path) -> Value {
    Value::Url(Url::from_file_path(p).map(|u| Rc::from(u.as_str())).unwrap_or_default())
}
/// A row or column. What is negative is beyond all of them.
fn position(a: &[Value], i: usize) -> usize {
    usize::try_from(arg(a, i).number() as i32).unwrap_or(usize::MAX)
}
fn array(o: &Obj, v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.as_ref().clone(),
        Value::Js(r) => match o.engine().js().unpack(r, Ty::Array) {
            Some(Value::Array(a)) => Rc::unwrap_or_clone(a),
            _ => vec![],
        },
        _ => vec![],
    }
}
pub fn register(e: &Engine) {
    folder::register(e);
    paths::register(e);
    permissions::register(e);
    settings::register(e);
    synchronizer::register(e);
    selection::register(e);
    system::register(e);
    table::register(e);
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_engine::{Error, Source};
    use std::sync::Arc;
    pub struct Document(pub &'static str);
    impl Source for Document {
        fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<Error>> {
            Ok(Arc::new(dux_qml::compile(url, self.0).unwrap()))
        }
    }
    pub fn create(qml: &'static str, config: LabsConfig) -> Obj {
        let e = Engine::new(Document(qml));
        e.provide(Rc::new(config));
        register(&e);
        e.on_warning(|w| panic!("{w}"));
        e.create("file:///Main.qml").unwrap()
    }
    pub fn temp_dir(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "dux-qt-labs-{}-{}-{name}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }
}
