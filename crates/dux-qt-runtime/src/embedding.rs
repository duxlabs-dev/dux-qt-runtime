use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dux_engine::Engine;
use xxhash_rust::xxh3::xxh3_64;

use crate::documents::path_of;

#[derive(Default)]
pub struct App {
    registrations: Vec<Box<dyn Fn(&Engine)>>,
    #[cfg(feature = "native")]
    connections: Vec<Box<dyn Fn(&Engine) -> Result<(), dux_engine::Error>>>,
    #[cfg(feature = "native")]
    pub(crate) layers: Vec<crate::native::Factory>,
    pub(crate) package_dir: Option<PathBuf>,
    pub(crate) package: Option<std::sync::Arc<crate::documents::package::Package>>,
    pub(crate) sources: BTreeMap<PathBuf, String>,
}

impl App {
    /// Called once per output on load and when an output appears. Return None to skip it.
    #[cfg(feature = "native")]
    pub fn layer(
        mut self,
        make: impl Fn(&Engine, &crate::native::Screen) -> Result<Option<crate::native::Layer>, Vec<dux_engine::Error>>
        + 'static,
    ) -> Self {
        crate::native::ahead();
        self.layers.push(Box::new(move |e, screen| screen.map_or(Ok(None), |s| make(e, s))));
        self
    }

    /// One application window per generation, independent of the output list.
    #[cfg(feature = "native")]
    pub fn toplevel<S: crate::native::View>(
        mut self,
        app_id: &str,
        title: &str,
        size: crate::native::Size,
        make: impl Fn(&Engine) -> Result<dux_engine::Obj, Vec<dux_engine::Error>> + 'static,
    ) -> Self {
        crate::native::ahead();
        let (id, title) = (app_id.to_owned(), title.to_owned());
        self.layers.push(Box::new(move |e, screen| {
            if screen.is_some() {
                return Ok(None);
            }
            crate::native::Layer::toplevel::<S>(make(e)?, &id, &title, size).map(Some)
        }));
        self
    }

    /// Resolve service handles after registration and before creating the root on each load.
    #[cfg(feature = "native")]
    pub fn connect(mut self, bind: impl Fn(&Engine) -> Result<(), dux_engine::Error> + 'static) -> Self {
        self.connections.push(Box::new(bind));
        self
    }

    #[cfg(feature = "native")]
    pub(crate) fn connect_services(&self, engine: &Engine) -> Result<(), Vec<dux_engine::Error>> {
        self.connections.iter().try_for_each(|bind| bind(engine).map_err(|error| vec![error]))
    }

    /// Registers `RuneSurface { name: "…" }` in this module. It shows the overlay of that name whenever `app` opens it.
    #[cfg(feature = "surfaces")]
    pub fn surfaces<S: 'static>(self, module: &'static str, app: crate::native::rune::App<S>) -> Self {
        crate::native::ahead();
        let surfaces = crate::native::Surfaces::of(app);
        self.register(move |engine| surfaces.register(engine, module))
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// Called once per generation, before the first component is linked.
    pub fn register(mut self, install: impl Fn(&Engine) + 'static) -> Self {
        self.registrations.push(Box::new(install));
        self
    }

    /// Replaces the component at this absolute file URL with an instance of a registered type.
    /// Panics for invalid module names, type names or URLs.
    pub fn replace(self, url: &str, module: &str, name: &str) -> Self {
        self.substitute(url, module, name, "")
    }

    /// Keep the singleton at this URL and use the registered object type as its implementation.
    #[cfg(feature = "native")]
    pub fn replace_singleton(self, url: &str, module: &str, name: &str) -> Self {
        self.substitute(url, module, name, "pragma Singleton\n")
    }

    fn substitute(mut self, url: &str, module: &str, name: &str, pragma: &str) -> Self {
        let identifier = |part: &str| {
            part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        };
        assert!(module.split('.').all(identifier) && identifier(name));
        let path = path_of(url).filter(|p| p.is_absolute()).expect("expected an absolute file URL");
        self.sources.insert(path, format!("{pragma}import {module} as Replacement\nReplacement.{name} {{}}"));
        self
    }

    pub fn run(self, file: impl AsRef<Path>) -> i32 {
        self.run_args(&["app".into(), "--path".into(), file.as_ref().to_string_lossy().into_owned()])
    }

    pub fn run_args(self, arguments: &[String]) -> i32 {
        // This program is started as a worker too, whatever arguments it makes up for its own shell.
        #[cfg(target_os = "linux")]
        {
            let own = crate::own_arguments();
            if crate::sandboxed::is_meant(&own) {
                return crate::launch(self, &own);
            }
        }
        crate::launch(self, arguments)
    }

    /// Only the types, without what the app shows itself.
    #[cfg(target_os = "linux")]
    pub(crate) fn types(self) -> Self {
        Self { registrations: self.registrations, ..Self::default() }
    }

    pub(crate) fn install(&self, engine: &Engine) {
        for register in &self.registrations {
            register(engine);
        }
    }

    pub(crate) fn replaced_nowhere(&self) -> impl Iterator<Item = &Path> {
        self.sources.keys().map(PathBuf::as_path).filter(|path| !path.exists())
    }

    pub(crate) fn custom_types(&self) -> bool {
        #[cfg(feature = "native")]
        if !self.connections.is_empty() || !self.layers.is_empty() {
            return true;
        }
        !self.registrations.is_empty()
    }

    // A user cache inside the package (including through a link) must not receive units, hints or check records.
    pub(crate) fn writable(&self, cache: &Path) -> bool {
        let Some(package) = &self.package_dir else { return true };
        cache.ancestors().find_map(|p| crate::documents::real(p).ok()).is_some_and(|p| !p.starts_with(package))
    }

    pub(crate) fn cache(&self, base: PathBuf) -> PathBuf {
        if self.sources.is_empty() && !self.custom_types() {
            return base;
        }
        let mut key = Vec::new();
        for (path, text) in &self.sources {
            key.extend_from_slice(path.as_os_str().as_encoded_bytes());
            key.push(0);
            key.extend_from_slice(text.as_bytes());
            key.push(0);
        }
        base.join(format!("app-{:016x}", xxh3_64(&key)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{documents::Documents, url_of};
    use dux_quick::item::ITEM;
    use dux_services::env::Env;

    #[test]
    fn a_replacement_without_an_original_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::write(at("Pill.qml"), "import QtQuick\nItem {}").unwrap();
        let mut app = App::new();
        for name in ["Pill.qml", "Pil.qml"] {
            app = app.replace(&url_of(&at(name)), "Test.Views", "Pill");
        }
        assert_eq!(app.replaced_nowhere().collect::<Vec<_>>(), [at("Pil.qml")]);
    }

    #[test]
    fn replace_one_url_and_switch_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Pill.qml");
        let other = dir.path().join("Other.qml");
        for file in [&path, &other] {
            std::fs::write(file, "import QtQuick\nItem { width: 23 }").unwrap();
        }
        let url = url_of(&path);
        let cache = dir.path().join("cache");
        for prefetch in [true, false] {
            for replace in [false, true, false] {
                let mut app = App::new().register(|e| e.register("Test.Views", &[], &[("Pill", &ITEM)]));
                let base = app.cache(cache.clone());
                if replace {
                    app = app.replace(&url, "Test.Views", "Pill");
                    assert_ne!(base, app.cache(cache.clone()));
                }
                let docs = Documents::open_with(
                    if prefetch { &path } else { &other },
                    Some(app.cache(cache.clone())),
                    Env::default(),
                    None,
                    Vec::new(),
                    &app,
                );
                docs.wait();
                let files = docs.files().clone();
                let engine = Engine::new(docs);
                dux_quick::register(&engine);
                app.install(&engine);
                for (file, width) in [(&path, if replace { 0. } else { 23. }), (&other, 23.)] {
                    let item = engine.create(&url_of(file)).unwrap();
                    assert_eq!(item.get_named("width").unwrap().number(), width);
                    item.destroy();
                }
                let original = engine.create(&format!("{url}?original")).unwrap();
                assert_eq!(original.get_named("width").unwrap().number(), 23.);
                original.destroy();
                assert!(!files.changed(&path));
                assert!(!files.changed(&other));
                std::fs::write(&other, "import QtQuick\nItem {}").unwrap();
                assert!(files.changed(&other));
                std::fs::write(&other, "import QtQuick\nItem { width: 23 }").unwrap();
                engine.shut_down();
            }
        }
    }
}
