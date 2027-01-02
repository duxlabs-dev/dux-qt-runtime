//! What `grabToImage` draws, saved and read back.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_conformance::{desktop::Desktop, files};
use dux_engine::Engine;
use dux_quick::host::Host;
use dux_rune::Offscreen;

const CASE: &str = r##"import QtQuick
Window {
    visible: true; width: 100; height: 100
    property int left: 3
    function save(o, name, size) {
        const done = g => { if (!g.saveToFile(DIR + name)) console.warn(name); if (!--left) Qt.quit() }
        size ? o.grabToImage(done, size) : o.grabToImage(done)
    }
    Rectangle {
        id: r; x: 10; width: 20; height: 10; color: "red"; opacity: 0.5; rotation: 90; scale: 2
        Rectangle { x: 15; width: 10; height: 5; color: "blue" }
    }
    Rectangle { id: hidden; visible: false; width: 20; height: 10; color: "#8000ff00" }
    Timer { interval: 1; running: true; onTriggered: { save(r, "r.png"); save(r, "big.png", Qt.size(40, 20)); save(hidden, "hidden.png") } }
}"##;

/// Runs it until it quits, in a folder of its own that it knows as `DIR`.
fn run(name: &str, code: &str, mut look: impl FnMut(&Engine)) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dux-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Case.qml");
    std::fs::write(&file, code.replace("DIR", &format!("{:?}", format!("{}/", dir.display())))).unwrap();
    let draw = Rc::new(Offscreen::default());
    let platform = Desktop::with_renderer(draw.text(), 2.0, draw.graphics_api());
    let in_frame = Rc::new(std::cell::Cell::new(false));
    let drawing = in_frame.clone();
    platform.draw_with(move |frame, scale| {
        assert!(drawing.get(), "the grab must take its picture in the window frame");
        draw.render(frame, scale)
    });
    let e = Engine::new(files::Files(None));
    e.provide(Rc::new(Host::new(platform.clone())));
    dux_quick::register(&e);
    e.on_warning(|w| panic!("{w}"));
    let quit = Rc::new(std::cell::Cell::new(false));
    let q = quit.clone();
    e.on_quit(move |_| q.set(true));
    let _root = e.create(&files::url_of(&file)).unwrap();
    let start = Instant::now();
    while !quit.get() {
        assert!(start.elapsed() < Duration::from_secs(90), "the pictures never came");
        e.poll();
        in_frame.set(true);
        platform.turn();
        in_frame.set(false);
        look(&e);
        std::thread::sleep(Duration::from_millis(1));
    }
    dir
}

#[test]
fn draws_an_item_without_its_own_place_and_opacity() {
    let dir = run("grab", CASE, |_| ());
    let look = |name: &str, points: [(u32, u32); 2]| {
        let p = image::open(dir.join(name)).unwrap().into_rgba8();
        (p.dimensions(), points.map(|(x, y)| p.get_pixel(x, y).0))
    };
    let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
    assert_eq!(look("r.png", [(2, 2), (38, 2)]), ((40, 20), [red, blue]));
    assert_eq!(look("big.png", [(2, 38), (77, 2)]), ((80, 40), [red, blue]));
    assert_eq!(look("hidden.png", [(1, 1), (38, 18)]), ((40, 20), [[0, 255, 0, 128]; 2]));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 60 pictures of 4 MB, of which the script has the last.
const OFTEN: &str = r##"import QtQuick
Window {
    visible: true; width: 500; height: 500
    property int left: 60
    property var last
    Rectangle { id: r; width: 500; height: 500; color: "red" }
    function again() { r.grabToImage(g => { last = g; if (--left) again(); else Qt.quit() }) }
    Timer { interval: 1; running: true; onTriggered: again() }
}"##;

#[test]
fn pictures_that_a_script_dropped_do_not_pile_up() {
    let mut most = 0;
    let dir = run("grab-often", OFTEN, |e| most = most.max(dux_quick::grab::bytes(e)));
    std::fs::remove_dir_all(dir).unwrap();
    assert!((8 << 20..64 << 20).contains(&most), "{} MB", most >> 20);
}
