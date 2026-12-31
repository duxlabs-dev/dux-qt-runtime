//! A picture still shows after its file was deleted or written over, though its pixels were let go.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use dux_conformance::{desktop::Desktop, files};
use dux_engine::{Engine, Obj, Value};
use dux_quick::host::Host;
use dux_quick::image::forget_drawings;
use dux_rune::Offscreen;

/// Draws the picture until its pixels are let go, waits for the file to change, and draws it again: where it was, and in
/// a second window that also wants mipmaps.
const CASE: &str = r##"import QtQuick
Window {
    id: w
    visible: true; width: 40; height: 20
    property int step: 0
    signal ready
    function grab(o, name, then) {
        o.grabToImage(g => { if (!g.saveToFile(DIR + name)) console.warn(name); then() }, Qt.size(20, 10))
    }
    function next() { if (++step < 8) grab(first, "before.png", next); else ready() }
    function again() {
        grab(first, "first.png", () => { other.active = true; wait.start() })
    }
    Image { id: first; width: 20; height: 10; source: DIR + "shown.png"; onStatusChanged: if (status === Image.Ready) w.next() }
    Timer { id: wait; interval: 1; onTriggered: grab(other.item.shown, "second.png", Qt.quit) }
    Loader {
        id: other; active: false
        sourceComponent: Window {
            property alias shown: second
            visible: true; width: 40; height: 20
            Image { id: second; width: 20; height: 10; mipmap: true; source: DIR + "shown.png" }
        }
    }
}"##;

fn save(path: &Path, color: [u8; 4]) {
    image::RgbaImage::from_pixel(1600, 800, image::Rgba(color)).save(path).unwrap();
}

/// A letter whose stem fills the picture.
fn save_text(path: &Path) {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="800"><text font-family="sans-serif"
        fill="#f00" transform="translate(800 400) scale(200)" y="35" text-anchor="middle" font-size="100">I</text></svg>"##;
    std::fs::write(path, svg).unwrap();
}

/// `lose` has all textures lost as well.
fn check(name: &str, change: &dyn Fn(&Path), lose: bool) {
    let dir = std::env::temp_dir().join(format!("dux-lost-{}-{name}-{lose}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, shown) = (dir.join("Case.qml"), dir.join("shown.png"));
    std::fs::write(&file, CASE.replace("DIR", &format!("{:?}", files::url_of(&dir) + "/"))).unwrap();
    match name {
        "text" => save_text(&shown),
        _ => save(&shown, [255, 0, 0, 255]),
    }

    let draw = Rc::new(RefCell::new(Rc::new(Offscreen::default())));
    let platform = Desktop::with_renderer(draw.borrow().text(), 1.0, draw.borrow().graphics_api());
    let renderer = draw.clone();
    platform.draw_with(move |frame, scale| renderer.borrow().render(frame, scale));
    let e = Engine::new(files::Files(None));
    e.provide(Rc::new(Host::new(platform.clone())));
    dux_quick::register(&e);
    e.on_warning(|w| panic!("{w}"));
    let quit = Rc::new(Cell::new(false));
    let q = quit.clone();
    e.on_quit(move |_| q.set(true));
    let root = e.create(&files::url_of(&file)).unwrap();
    let ready = Rc::new(Cell::new(false));
    let r = ready.clone();
    root.on(root.ty().signal_named("ready").unwrap(), move |_, _| r.set(true));

    let start = Instant::now();
    while !quit.get() {
        assert!(start.elapsed() < Duration::from_secs(20), "{name}: the pictures never came");
        e.poll();
        platform.turn();
        if ready.take() {
            change(&shown);
            if lose {
                let new = Rc::new(Offscreen::default());
                drop(draw.replace(new));
            }
            e.invoke(&root, "again", &[]).unwrap().unwrap();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    for at in ["before.png", "first.png", "second.png"] {
        let p = image::open(dir.join(at)).unwrap().into_rgba8();
        assert!(
            p.pixels().all(|p| p.0 == [255, 0, 0, 255]),
            "{name}, lost textures {lose}: {at} {:?}",
            p.get_pixel(5, 5)
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_picture_outlives_its_file() {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let blue = [0, 0, 255, 255];
    for lose in [false, true] {
        check("deleted", &|p| std::fs::remove_file(p).unwrap(), lose);
        let replace = |p: &Path| {
            let new = p.with_file_name("new.png");
            save(&new, blue);
            std::fs::rename(new, p).unwrap();
        };
        check("replaced", &replace, lose);
        check("rewritten", &|p| save(p, blue), lose);
        check("truncated", &|p| std::fs::write(p, "").unwrap(), lose);
        check("text", &|p| std::fs::remove_file(p).unwrap(), lose);
    }
}

/// A pattern is drawn into a canvas, which is frozen and goes again, as the shell does with its wallpaper.
const PATTERN: &str = r##"import QtQuick
Window {
    id: w
    visible: true; width: 700; height: 700
    property int done: 0
    property int side: 0
    property string name
    function show(side, name) { w.side = side; w.name = name; made.active = true }
    function save(name) {
        made.item.grabToImage(g => { if (!g.saveToFile(name)) console.warn(name); done++ })
    }
    function freeze() { frozen.scheduleUpdate() }
    function saveFrozen(name) {
        frozen.grabToImage(g => { if (!g.saveToFile(name)) console.warn(name); done++ })
    }
    function saveLarge(name) {
        frozen.grabToImage(g => { if (!g.saveToFile(name)) console.warn(name); done++ }, Qt.size(700, 700))
    }
    function hide() { made.active = false; Qt.callLater(() => done++) }
    ShaderEffectSource {
        id: frozen
        width: 300; height: 300
        live: false; hideSource: true; sourceItem: box
        onScheduledUpdateCompleted: done++
    }
    Item { id: box; width: 300; height: 300
      Loader {
        id: made; active: false
        sourceComponent: Canvas {
            width: w.side; height: w.side
            readonly property url pattern: Qt.resolvedUrl("shown.svg")
            Component.onCompleted: loadImage(pattern)
            onImageLoaded: requestPaint()
            onPaint: {
                if (!isImageLoaded(pattern))
                    return
                const ctx = getContext("2d")
                ctx.fillStyle = ctx.createPattern(pattern, "repeat")
                ctx.fillRect(0, 0, width, height)
                Qt.callLater(w.save, w.name)
            }
        }
      }
    }
}"##;

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="600">
<circle cx="150" cy="130" r="110" fill="none" stroke="#c03020" stroke-width="9"/>
<path d="M0 600C200 200 400 500 600 0V600Z" fill="#2050a0" fill-opacity=".5"/></svg>"##;

/// The pictures are the process's, and each of these tests counts what goes.
static ALONE: Mutex<()> = Mutex::new(());

struct Stage {
    e: Engine,
    platform: Rc<Desktop>,
    draw: Rc<Offscreen>,
    root: Obj,
    dir: PathBuf,
}

impl Stage {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("dux-pattern-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Case.qml");
        std::fs::write(&file, PATTERN).unwrap();
        std::fs::write(dir.join("shown.svg"), SVG).unwrap();
        let draw = Rc::new(Offscreen::default());
        let platform = Desktop::with_renderer(draw.text(), 1.0, draw.graphics_api());
        let renderer = draw.clone();
        platform.draw_with(move |frame, scale| renderer.render(frame, scale));
        let e = Engine::new(files::Files(None));
        e.provide(Rc::new(Host::new(platform.clone())));
        dux_quick::register(&e);
        e.on_warning(|w| panic!("{w}"));
        let root = e.create(&files::url_of(&file)).unwrap();
        Self { e, platform, draw, root, dir }
    }

    /// Runs `step` of the script, which counts `done` up once it is over.
    fn step(&self, step: &str, args: &[Value]) {
        let done = || self.root.get_named("done").unwrap().number() as u32;
        let (before, start) = (done(), Instant::now());
        self.e.invoke(&self.root, step, args).unwrap().unwrap();
        while done() == before {
            assert!(start.elapsed() < Duration::from_secs(20), "{step} never ended");
            self.e.poll();
            self.platform.turn();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn picture(&self, step: &str, side: Option<f64>) -> image::RgbaImage {
        let path = self.dir.join("grabbed.png");
        let name = Value::str(path.to_str().unwrap());
        let args: Vec<_> = side.map(Value::from).into_iter().chain([name]).collect();
        self.step(step, &args);
        image::open(path).unwrap().into_rgba8()
    }

    fn forget(&self) -> usize {
        forget_drawings(&self.e)
    }

    fn show(&self, side: f64) -> image::RgbaImage {
        self.picture("show", Some(side))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_pattern_that_was_let_go_is_drawn_again() {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    const BYTES: usize = 600 * 600 * 4;
    let (s, fresh) = (Stage::new("again"), Stage::new("fresh"));
    let (small, wide) = (s.show(300.), fresh.show(650.));
    assert!(small.dimensions() == (300, 300) && wide.dimensions() == (650, 650));
    assert!(small.pixels().any(|p| p.0[3] == 255) && small.pixels().any(|p| p.0[3] == 0));
    // It stays for as long as a canvas has it, which may lose its texture.
    assert_eq!(s.forget(), 0);
    s.draw.lose_gpu();
    assert!(s.picture("save", None) == small);
    for _ in 0..2 {
        s.step("hide", &[]);
        assert_eq!((s.forget(), s.forget()), (BYTES, 0));
        assert!(s.show(650.) == wide, "at another size");
        s.step("hide", &[]);
        assert_eq!(s.forget(), BYTES);
        s.draw.lose_gpu();
        assert!(s.show(300.) == small, "on another GPU");
    }
}

#[test]
fn a_frozen_source_draws_a_pattern_again_that_was_let_go() {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let (s, other) = (Stage::new("frozen"), Stage::new("kept"));
    let shown = s.show(300.);
    s.step("freeze", &[]);
    // This one never lets go.
    other.show(300.);
    other.step("freeze", &[]);
    let large = other.picture("saveLarge", None);
    assert_eq!(large.dimensions(), (700, 700));
    assert!(s.picture("saveFrozen", None) == shown);
    assert_eq!(s.forget(), 0, "the canvas is there");
    s.step("hide", &[]);
    assert_eq!((s.forget(), s.forget()), (600 * 600 * 4, 0));
    assert!(s.picture("saveFrozen", None) == shown, "from its texture");
    assert!(s.picture("saveLarge", None) == large, "at another size");
    s.forget();
    let file = s.dir.join("shown.svg");
    std::fs::remove_file(&file).unwrap();
    for _ in 0..2 {
        s.draw.lose_gpu();
        assert!(s.picture("saveFrozen", None) == shown, "on another GPU");
        assert!(s.picture("saveLarge", None) == large, "on another GPU at another size");
        assert_eq!((s.forget(), s.forget()), (600 * 600 * 4, 0));
    }
    // A canvas that wants it now loads it as at first.
    std::fs::write(file, SVG).unwrap();
    assert!(s.show(300.) == shown);
}

#[test]
fn resizing_during_decode_releases_only_the_superseded_image() {
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let s = Stage::new("resize");
    save(&s.dir.join("shown.png"), [255, 0, 0, 255]);
    let file = s.dir.join("Preview.qml");
    let qml = r#"import QtQuick
Image {
    property bool ready: status === Image.Ready
    source: "shown.png"
    sourceSize.width: 1600
    Component.onCompleted: sourceSize.width = 1500
}"#;
    std::fs::write(&file, qml).unwrap();
    let requests = Rc::new(Cell::new(0));
    let count = requests.clone();
    s.e.provided::<Host>().unwrap().on_large_let_go(move || count.set(count.get() + 1));
    let image = s.e.create(&files::url_of(&file)).unwrap();
    let start = Instant::now();
    while requests.get() == 0 || !image.get_named("ready").unwrap().truthy() {
        assert!(start.elapsed() < Duration::from_secs(20), "the two reads never finished");
        s.e.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(requests.get(), 1);
    assert_eq!((s.forget(), s.forget()), (1600 * 800 * 4, 0));
}
