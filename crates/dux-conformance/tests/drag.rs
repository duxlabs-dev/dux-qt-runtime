//! `startDrag()` returns when the drag has ended, while the window goes on.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use dux_conformance::{desktop::Desktop, files};
use dux_engine::{Atom, Engine, Obj};
use dux_quick::host::Host;

/// As dux-shell drags things out: a picture of the item, then a turn of the event loop, then the drag.
const CASE: &str = r##"import QtQuick
Window {
    id: win
    visible: true; width: 100; height: 100
    property string log
    property int go
    property int ticks
    onGoChanged: go == 1 ? launcher.launch(ghost, { "text/plain": "hi" }) : log += "beside;"
    Rectangle { id: ghost; width: 20; height: 10 }
    Item {
        id: launcher
        property var grabbed
        signal finished(int action)
        Drag.dragType: Drag.None
        Drag.onDragStarted: win.log += "started;"
        Drag.onDragFinished: a => win.log += "signal " + a + ";"
        function launch(item, data) {
            item.grabToImage(result => {
                grabbed = result
                launcher.Drag.mimeData = data
                launcher.Drag.imageSource = result.url
                Qt.callLater(() => {
                    launcher.Drag.active = true
                    const action = launcher.Drag.startDrag(Qt.CopyAction | Qt.MoveAction)
                    win.log += "returned " + action + " " + launcher.Drag.active + ";"
                    launcher.Drag.mimeData = {}
                    launcher.finished(action)
                })
            })
        }
        onFinished: a => win.log += "finished " + a + ";"
    }
    Timer { interval: 1; running: true; repeat: true; onTriggered: win.ticks++ }
}"##;

struct Case {
    e: Engine,
    platform: Rc<Desktop>,
    root: Obj,
    warned: Rc<RefCell<Vec<String>>>,
}

impl Case {
    fn new(name: &str) -> Self {
        let file = std::env::temp_dir().join(format!("dux-drag-{name}-{}.qml", std::process::id()));
        std::fs::write(&file, CASE).unwrap();
        let platform = Desktop::new(Path::new("fonts"));
        let e = Engine::new(files::Files(None));
        e.provide(Rc::new(Host::new(platform.clone())));
        dux_quick::register(&e);
        let warned = Rc::<RefCell<Vec<String>>>::default();
        let w = warned.clone();
        e.on_warning(move |m| w.borrow_mut().push(m.to_string()));
        let root = e.create(&files::url_of(&file)).unwrap();
        std::fs::remove_file(file).unwrap();
        let case = Self { e, platform, root, warned };
        case.turns(5);
        case.go();
        for _ in 0..200 {
            case.turns(1);
            if case.platform.dragged().is_some() {
                return case;
            }
        }
        panic!("no drag began: {:?}", case.warned.borrow());
    }

    fn turns(&self, n: usize) {
        for _ in 0..n {
            self.e.poll();
            self.platform.turn();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn slot(&self, name: &str) -> usize {
        self.root.ty().slot(Atom::new(name)).unwrap()
    }

    fn go(&self) {
        let slot = self.slot("go");
        self.root.set(slot, self.root.num(slot) + 1.0);
    }

    fn log(&self) -> String {
        self.root.string(self.slot("log")).to_string()
    }
}

#[test]
fn start_drag_returns_the_action_when_the_drag_has_ended() {
    let c = Case::new("ends");
    let drag = c.platform.dragged().unwrap();
    assert_eq!((drag.actions, drag.data), (3, vec![("text/plain".into(), b"hi".to_vec())]));
    assert!(drag.image.is_some());
    let ticks = c.root.num(c.slot("ticks"));
    c.turns(20);
    c.go();
    assert!(c.root.num(c.slot("ticks")) > ticks);
    assert_eq!(c.log(), "started;beside;");
    c.platform.end_drag(2);
    c.turns(3);
    assert_eq!(c.log(), "started;beside;signal 2;returned 2 false;finished 2;");
    assert_eq!(*c.warned.borrow(), Vec::<String>::new());
}

#[test]
fn a_window_that_goes_ends_the_drag() {
    let c = Case::new("goes");
    c.root.destroy();
    c.turns(3);
    // The code went on, and found its objects gone.
    let warned = c.warned.borrow().join("\n");
    assert!(warned.ends_with(":25: TypeError: Cannot read property 'log' of null"), "{warned}");
    c.platform.end_drag(2);
    c.turns(3);
    assert_eq!(c.warned.borrow().len(), 1);
    c.e.shut_down();
}

#[test]
fn a_reload_during_a_drag_is_silent() {
    let c = Case::new("reloads");
    c.root.destroy();
    c.e.shut_down();
    c.platform.end_drag(2);
    c.turns(3);
    assert_eq!(*c.warned.borrow(), Vec::<String>::new());
}
