// Ported from dux-qt-runtime (LGPL-3.0-only).
use dux_engine::Engine;
use dux_quick::image::{ImageData, ImageProvider, ImageReply, add_image_provider, decode_icon};
use dux_scene::{Pixels, Platform, Size, ThemeIcons};
use dux_services::{
    env::Env,
    icons::{self, IconLookup, IconPaths, IconRequest},
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

/// Draws the icons of a theme or of the system, on any thread.
pub struct Icons {
    env: Env,
    theme: String,
    lookup: OnceLock<IconLookup>,
    system: Option<Arc<dyn ThemeIcons>>,
}
struct Provider(Arc<Icons>);

// Kept on the engine thread and replaced with the provider on theme/index changes.
#[derive(Default)]
struct Available(RefCell<HashMap<String, bool>>);

/// Without the name of a theme, the icons of the system come first.
pub fn install(e: &Engine, env: &Env, theme: &str, platform: Option<&dyn Platform>) {
    let system = platform.filter(|_| theme.is_empty()).and_then(Platform::theme_icons);
    let icons = Arc::new(Icons { env: env.clone(), theme: theme.into(), lookup: OnceLock::new(), system });
    if !theme.is_empty() {
        let weak = Arc::downgrade(&icons);
        dux_quick::worker::submit(move || {
            if let Some(icons) = weak.upgrade() {
                icons.lookup().prepare(&icons.env.app_cache().join("icon-dirs"));
            }
        });
    }
    add_image_provider(e, "icon", Arc::new(Provider(icons.clone())));
    add_image_provider(e, "kirigami", icons.clone());
    e.provide(Rc::new(icons));
    e.provide(Rc::new(Available::default()));
}

/// The size in pixels to draw an icon at, and the scale to look its file up for. A size that was asked for is looked
/// up in pixels, as in the original.
pub fn target(size: Size, scale: f64) -> (u32, u32, u32) {
    let side = size.w.max(size.h);
    if side <= 0. {
        let scale = scale.ceil().max(1.) as u32;
        return (icons::DEFAULT_SIZE * scale, icons::DEFAULT_SIZE * scale, scale);
    }
    let pixels = |v: f64| ((if v > 0. { v } else { side } * scale).round() as u32).clamp(1, 4096);
    (pixels(size.w), pixels(size.h), 1)
}

// iconFile exposes the asynchronous index. hasThemeIcon and iconPath(name,
// true) must answer on the first binding evaluation, even before that scan.
pub fn has(e: &Engine, name: &str) -> bool {
    let Some(available) = e.provided::<Available>() else { return false };
    let mut names = available.0.borrow_mut();
    if let Some(&known) = names.get(name) {
        return known;
    }
    let present = e.provided::<Arc<Icons>>().is_some_and(|icons| icons.has(name));
    if names.len() >= 1024 {
        names.clear();
    }
    names.insert(name.to_owned(), present);
    present
}

impl Icons {
    fn has(&self, name: &str) -> bool {
        self.system.as_ref().is_some_and(|s| s.has(name)) || self.lookup().has_icon(name)
    }

    fn lookup(&self) -> &IconLookup {
        self.lookup.get_or_init(|| IconLookup::new(IconPaths::new(&self.env), &self.theme, "hicolor"))
    }

    /// None if there is no such icon, or it can't be drawn.
    pub fn draw(&self, request: &IconRequest, width: u32, height: u32, scale: u32) -> Option<Pixels> {
        let system = |name: &str| self.system.as_ref()?.draw(name, width, height);
        let files = |request: &IconRequest| {
            icons::icon_files(self.lookup(), request, width.min(height) / scale, scale)
                .into_iter()
                .find_map(|file| decode_icon(&file.read().ok()?, file.path.parent(), width, height).ok())
        };
        if self.system.is_none() {
            return files(request);
        }
        // One name after the other, and the path last.
        let icon = IconRequest { icon: request.icon.clone(), color: request.color.clone(), ..Default::default() };
        system(&request.icon).or_else(|| files(&icon)).or_else(|| system(&request.fallback)).or_else(|| files(request))
    }
}

impl ImageProvider for Provider {
    fn request(&self, id: &str, size: Size, scale: f64, done: ImageReply) {
        let (width, height, factor) = target(size, scale);
        let icon = self.0.draw(&IconRequest::parse(id), width, height, factor);
        done(Ok(ImageData::Pixels(icon.unwrap_or_else(|| missing(width, height)))));
    }
}

pub fn missing(width: u32, height: u32) -> Pixels {
    let (width, height, rgba) = icons::missing_icon(width, height);
    Pixels { width, height, rgba: rgba.into() }
}

#[test]
fn icons_of_the_system() {
    struct System;
    impl ThemeIcons for System {
        fn has(&self, name: &str) -> bool {
            name == "folder"
        }
        fn draw(&self, name: &str, width: u32, height: u32) -> Option<Pixels> {
            self.has(name).then(|| Pixels { width, height, rgba: vec![1, 1, 1, 255].into() })
        }
    }
    let icons =
        Icons { env: Env::default(), theme: String::new(), lookup: OnceLock::new(), system: Some(Arc::new(System)) };
    let draw = |id: &str| icons.draw(&IconRequest::parse(id), 8, 4, 2).map(|p| (p.width, p.height, p.rgba));
    assert_eq!(draw("folder?color=ff8800"), Some((8, 4, vec![1, 1, 1, 255].into())));
    assert_eq!(draw("absent?fallback=folder"), Some((8, 4, vec![1, 1, 1, 255].into())));
    assert_eq!(draw("absent"), None);
    assert!(icons.has("folder") && !icons.has("absent"));
}

#[test]
fn fallback_file() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().to_str().unwrap();
    let env = Env::default().with("HOME", path).with("XDG_DATA_HOME", path).with("XDG_DATA_DIRS", path);
    let icon = tmp.path().join("test.svg");
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="4" height="2"/></svg>"#;
    std::fs::write(&icon, svg).unwrap();
    let url = icons::icon_url("absent", "", icon.to_str().unwrap());
    let draw = |url: &str, size, scale| {
        let provider = Provider(Arc::new(Icons {
            env: env.clone(),
            theme: "hicolor".into(),
            lookup: OnceLock::new(),
            system: None,
        }));
        let (tx, rx) = std::sync::mpsc::channel();
        let id = url.strip_prefix(icons::URL_PREFIX).unwrap();
        provider.request(id, size, scale, Box::new(move |v| tx.send(v).unwrap()));
        let Ok(ImageData::Pixels(p)) = rx.recv().unwrap() else { panic!() };
        (p.width, p.height, p.rgba[..4].to_vec())
    };
    assert_eq!(draw(&url, Size { w: 16., h: 16. }, 2.), (32, 16, vec![0, 0, 0, 255]));
    assert_eq!(draw(&url, Size::default(), 1.), (100, 50, vec![0, 0, 0, 255]));
    assert_eq!(draw("image://icon/absent", Size { w: 7., h: 0. }, 1.).0, 8);
}

#[test]
fn theme_available_before_file_index() {
    let dir = tempfile::tempdir().unwrap();
    let theme = dir.path().join("icons/Test");
    std::fs::create_dir_all(theme.join("16x16")).unwrap();
    std::fs::write(theme.join("index.theme"), "[Icon Theme]\nName=Test\nDirectories=16x16\n[16x16]\nSize=16\n")
        .unwrap();
    std::fs::write(theme.join("16x16/row.svg"), "<svg/>").unwrap();
    let root = dir.path().to_str().unwrap();
    let env = Env::default().with("HOME", root).with("USERPROFILE", root).with("XDG_DATA_DIRS", root);
    let o = super::tests::qml("QtObject { property string name: Quickshell.iconTheme }");
    install(o.engine(), &env, "Test", None);
    assert!(has(o.engine(), "row"));
    assert!(!has(o.engine(), "row-other"));
    std::fs::rename(theme.join("16x16/row.svg"), theme.join("16x16/row-other.svg")).unwrap();
    install(o.engine(), &env, "Test", None);
    assert!(!has(o.engine(), "row"));
    assert!(has(o.engine(), "row-other"));
    o.destroy();
}

/// A binding, or a handler alone, hears of the index of a theme that was only set.
#[test]
fn whoever_follows_the_index_hears_of_it() {
    use dux_services::{icons::IconThemeIndex, log::Logger};
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("icons/Test/48")).unwrap();
    std::fs::write(dir.path().join("icons/Test/48/row.svg"), "<svg/>").unwrap();
    let root = dir.path().to_str().unwrap();
    let env = Env::default().with("HOME", root).with("USERPROFILE", root).with("XDG_DATA_DIRS", root);
    for follow in [
        "property bool found: Quickshell.iconFile('row') !== ''",
        "property bool found: Quickshell.iconIndexRevision > 0 && Quickshell.iconFile('row') !== ''",
        "property bool found; property var c: Connections { target: Quickshell; \
         function onIconIndexRevisionChanged() { found = Quickshell.iconFile('row') !== '' } }",
    ] {
        let set = "Component.onCompleted: Quickshell.iconTheme = 'Test'";
        let e = Engine::new(super::tests::source(&format!("QtObject {{ {follow}\n{set} }}")));
        dux_quick::register(&e);
        super::register(&e);
        let icons = IconThemeIndex::start(&env, "", &Logger::default(), dux_services::service::noop_waker());
        let icons = Some(Rc::new(RefCell::new(icons)));
        e.provide(Rc::new(super::ShellConfig { env: env.clone(), icons, ..Default::default() }));
        e.on_warning(|e| panic!("{e}"));
        let o = e.create("file:///tmp/Test.qml").unwrap_or_else(|es| panic!("{es:?}"));
        let start = Instant::now();
        while !o.get_named("found").unwrap().truthy() {
            assert!(start.elapsed() < Duration::from_secs(10), "{follow}");
            e.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        o.destroy();
    }
}
