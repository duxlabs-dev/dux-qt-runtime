//! A plugin as a shell has it, with QML at both ends and nothing made up but the screen.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dux_engine::{Obj, Value};
use dux_scene::{
    Button, ClientBuffers, ClientFrame, ClientGpu, ClientMemory, ClientSurface, ClientTold, InputEvent, KeyEvent,
    KeyboardState, Modifiers, Point, WindowRole,
};
use dux_services::ipc::{IpcRegistry, IpcValue};
use fake::{Fake, Glass};

#[path = "../../../dux-shell/tests/fake/mod.rs"]
mod fake;

const SHELL: &str = r##"
import Quickshell.Io
import Quickshell.Sandbox
Scope {
    id: root
    property string said: ""
    property string copied: ""
    function turnGreen() { sandbox.context = { color: "#00ff00" } }
    property Sandbox sandbox: Sandbox {
        entry: "ENTRY"
        context: ({ color: "#ff0000", secret: "SECRET" })
        softwareRenderer: true
        hostProcesses: true
        ipcTargets: true
        reservedIpcTargets: ["reserved"]
        layerSurfaces: true
        layerMark: Item {
            property var window
            width: 20; height: 20
            MouseArea { anchors.fill: parent; onClicked: root.sandbox.running = false }
        }
        running: true
        onRequest: request => {
            if (request.name === "process" && request.args.command[0] === "cat")
                request.spawn({ command: request.args.command });
            else
                request.fail("not this");
        }
        onMessage: (name, data) => root.said += `${name} ${JSON.stringify(data)}\n`
        onClipboardCopied: text => root.copied = text
        onExited: code => root.said += `exited ${code} ${error}\n`
    }
    property SandboxSurface pill: item
    FloatingWindow {
        implicitWidth: 200; implicitHeight: 100
        SandboxSurface { id: item; x: 20; y: 10; width: 120; height: 40; sandbox: root.sandbox; name: "pill"; fill: true }
    }
}"##;

const PLUGIN: &str = r##"
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Sandbox
Scope {
    SandboxWindow {
        name: "pill"
        implicitWidth: 50; implicitHeight: 20
        Rectangle {
            anchors.fill: parent
            color: SandboxHost.context.color
            TextInput { id: input; focus: true; onTextChanged: SandboxHost.send("typed", text) }
            MouseArea {
                anchors.fill: parent
                onClicked: mouse => {
                    SandboxHost.send("clicked", [mouse.x, mouse.y, parent.width, parent.height]);
                    input.forceActiveFocus();
                    Quickshell.clipboardText = "from the plugin";
                    panel.visible = true;
                }
            }
        }
    }
    PanelWindow {
        id: panel
        visible: false
        anchors.top: true
        implicitWidth: 80; implicitHeight: 30
        color: "#0000ff"
    }
    Process {
        command: ["cat", SandboxHost.context.secret]
        running: true
        stdout: StdioCollector { onStreamFinished: SandboxHost.send("read", text) }
    }
    Process {
        command: ["touch", "/tmp/x"]
        running: true
        onRunningChanged: if (!running) SandboxHost.send("refused", true)
    }
    IpcHandler {
        target: "plugin"
        function greet(name: string): string { SandboxHost.send("greeted", name); return name }
    }
    IpcHandler {
        target: "reserved"
        function greet(name: string): string { return name }
    }
}"##;

/// Has what it was last given to draw, and says at once that it is on the screen.
struct Picture {
    later: mpsc::Sender<()>,
    told: Rc<dyn Fn(ClientTold)>,
    shows: RefCell<Option<ClientFrame>>,
    due: RefCell<Option<u64>>,
}
impl ClientSurface for Picture {
    fn texture(&self) -> u64 {
        1
    }
    fn show(&self, frame: Option<ClientFrame>) {
        self.due.replace(frame.as_ref().map(|frame| frame.commit));
        self.shows.replace(frame);
        self.later.send(()).unwrap();
    }
}
impl Picture {
    /// Its size, and the first pixel as blue, green, red and alpha.
    fn looks(&self) -> Option<((u32, u32), [u8; 4])> {
        let frame = self.shows.borrow();
        let ClientFrame { size, memory: ClientMemory::Pixels { bytes, .. }, .. } = frame.as_ref()? else { return None };
        Some((*size, (**bytes).as_ref().first_chunk().copied()?))
    }
}

struct Pictures {
    later: mpsc::Sender<()>,
    all: RefCell<Vec<Rc<Picture>>>,
}
impl ClientBuffers for Pictures {
    fn gpu(&self) -> Option<ClientGpu> {
        None
    }
    fn surface(&self, told: Rc<dyn Fn(ClientTold)>) -> Rc<dyn ClientSurface> {
        let (later, shows, due) = (self.later.clone(), RefCell::default(), RefCell::default());
        let picture = Rc::new(Picture { later, told, shows, due });
        self.all.borrow_mut().push(picture.clone());
        picture
    }
}

struct Shell {
    root: Obj,
    platform: Rc<Fake>,
    pictures: Rc<Pictures>,
    woken: Receiver<()>,
}
impl Shell {
    fn turn(&self) {
        self.platform.turn();
        self.root.engine().poll();
        let pictures = self.pictures.all.borrow().clone();
        for picture in pictures {
            if let Some(commit) = picture.due.take() {
                (picture.told)(ClientTold::Presented(commit));
            }
        }
    }
    fn until<T>(&self, what: &str, mut found: impl FnMut(&Self) -> Option<T>) -> T {
        let end = Instant::now() + super::LONG;
        loop {
            self.turn();
            if let Some(found) = found(self) {
                return found;
            }
            let now = Instant::now();
            let next = self.root.engine().next_due().map_or(end, |due| due.min(end));
            assert!(now < end, "{what}: nothing came after\n{}{:?}", self.text("said"), self.pictures());
            _ = self.woken.recv_timeout(next.saturating_duration_since(now).max(Duration::from_millis(1)));
        }
    }
    fn pictures(&self) -> Vec<((u32, u32), [u8; 4])> {
        self.pictures.all.borrow().iter().filter_map(|picture| picture.looks()).collect()
    }
    fn text(&self, name: &str) -> String {
        self.root.get_named(name).unwrap().text().to_string()
    }
    fn said(&self, line: &str) {
        self.until(line, |shell| shell.text("said").lines().any(|said| said == line).then_some(()));
    }
    fn looks(&self, wanted: ((u32, u32), [u8; 4])) {
        self.until(&format!("{wanted:?}"), |shell| shell.pictures().contains(&wanted).then_some(()));
    }
    fn panel(&self) -> Option<Rc<Glass>> {
        self.platform.open_windows().into_iter().find(|window| matches!(window.spec.role, WindowRole::Layer(_)))
    }
}

fn click(window: &Glass, x: f64, y: f64) {
    let (pos, button, modifiers, time_ms) = (Point::new(x, y), Button::LEFT, Modifiers(0), 1);
    window.handler.input(InputEvent::PointerMove { pos, modifiers, time_ms });
    window.handler.input(InputEvent::PointerPress { pos, button, modifiers, time_ms });
    window.handler.input(InputEvent::PointerRelease { pos, button, modifiers, time_ms });
}

/// The key next to Caps Lock.
const CONTROL: Modifiers = Modifiers(0x0400_0000);
const KEYS: &str = r#"xkb_keymap {
    xkb_keycodes { <A> = 38; <V> = 55; };
    xkb_types { type "ONE_LEVEL" { modifiers = none; level_name[1] = "Any"; }; };
    xkb_compat { };
    xkb_symbols { key <A> { [ a ] }; key <V> { [ v ] }; };
};
"#;
fn type_a(window: &Glass) {
    press_key(window, 'A', Modifiers(0), 38);
}
fn press_key(window: &Glass, key: char, modifiers: Modifiers, scan_code: u32) {
    for pressed in [true, false] {
        window.handler.input(InputEvent::Key(KeyEvent {
            pressed,
            key: key.into(),
            text: String::new(),
            modifiers,
            repeat: false,
            plain: 0,
            scan_code,
            time_ms: 2,
        }));
    }
}

pub fn plugin() {
    if !super::draws() {
        return println!("Skipped, as there is no driver that draws on the processor");
    }
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().canonicalize().unwrap();
    fs::create_dir(at.join("plugin")).unwrap();
    fs::write(at.join("plugin/shell.qml"), PLUGIN).unwrap();
    fs::write(at.join("secret"), "a secret").unwrap();
    let (wake, woken) = mpsc::channel();
    let pictures = Rc::new(Pictures { later: wake.clone(), all: RefCell::default() });
    let platform = Fake::new(None, None);
    platform.pictures.replace(Some(pictures.clone()));
    let body = SHELL
        .replace("ENTRY", at.join("plugin/shell.qml").to_str().unwrap())
        .replace("SECRET", at.join("secret").to_str().unwrap());
    let wake = Mutex::new(wake);
    let root = fake::prepared(&platform, dux_shell::ShellConfig::default(), &body, |engine| {
        engine.set_waker(Arc::new(move || _ = wake.lock().unwrap().send(())));
    });
    dux_shell::reload(&root, None);
    let shell = Shell { root, platform, pictures, woken };

    shell.looks(((120, 40), [0, 0, 255, 255]));
    shell.said(r#"read "a secret""#);
    shell.said("refused true");

    // Its picture comes just before it takes clicks.
    let pill = shell.root.get_named("pill").unwrap().as_object().unwrap();
    shell.until("the window", |_| pill.get_named("mapped").unwrap().truthy().then_some(()));
    let window = shell.platform.open_windows()[0].clone();
    click(&window, 50., 30.);
    shell.said("clicked [30,20,120,40]");
    type_a(&window);
    shell.said(r#"typed "a""#);
    shell.until("the clipboard", |shell| (shell.text("copied") == "from the plugin").then_some(()));
    // Right after that, the user copies something else and pastes it.
    shell.platform.board.text.replace("from elsewhere".into());
    let host = shell.root.engine().provided::<dux_quick::host::Host>().unwrap();
    host.tell(&dux_scene::AppEvent::ClipboardChanged);
    let control = [4, 0, 0, 0];
    shell.platform.keys.replace(Some(KeyboardState {
        keymap: KEYS.as_bytes().into(),
        modifiers: control,
        repeat: (0, 0),
    }));
    press_key(&window, 'V', CONTROL, 55);
    shell.said(r#"typed "afrom elsewhere""#);

    let mut targets = dux_shell::ipc_registry(shell.root.engine());
    assert!(targets.target("reserved").is_none());
    let answer = targets.call("plugin", "greet", vec![IpcValue::String("you".into())]);
    assert_eq!(answer, IpcValue::Void);
    shell.said(r#"greeted "you""#);

    let sandbox = shell.root.get_named("sandbox").unwrap().as_object().unwrap();
    _ = shell.root.engine().invoke(&shell.root, "turnGreen", &[]).unwrap();
    shell.looks(((120, 40), [0, 255, 0, 255]));

    let panel = shell.until("the panel", Shell::panel);

    shell.looks(((80, 30), [255, 0, 0, 255]));
    // The mark is on top of what the plugin draws, so it can't keep the user from it.
    click(&panel, 5., 5.);
    shell.until("the end", |shell| shell.panel().is_none().then_some(()));
    assert!(matches!(sandbox.get_named("running"), Some(Value::Bool(false))));
    let kept = shell.pictures.all.borrow().iter().filter(|picture| Rc::strong_count(picture) > 1).count();
    assert_eq!(kept, 0, "the shell still has pictures of it");
    shell.root.engine().shut_down();
}
