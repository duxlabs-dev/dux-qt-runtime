//! What a screen reader gets of a window, on a bus of the case's own.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use dux_scene::*;
use rune_dbus::{
    CallContext, Connection, DecodeBody, Decoder, EncodeBody, EncodedBody, Interface, MethodError, ObjectPath, Value,
};

use super::client::{Case, run};
use super::input::{act, open, until};
use super::server::Options;
use super::toplevels::{Kept, shown, step};

pub const CASES: &[Case] = &[("is_read_and_acted_on", is_read_and_acted_on)];

const TIMEOUT: Duration = Duration::from_secs(2);
const BUTTON: u32 = 0x2b;
const EDIT: u32 = 0x2a;

/// AT-SPI's.
const ROLE_BUTTON: u32 = 43;
const ROLE_ENTRY: u32 = 79;

/// The name on the bus and the path of an object.
type Address = (String, ObjectPath);

struct Bus {
    daemon: Child,
    address: String,
}

impl Bus {
    /// Listens where the environment says that the session's bus is.
    fn start() -> Self {
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").expect("an address");
        let config = std::path::Path::new(&std::env::var("XDG_RUNTIME_DIR").expect("a directory")).join("bus.conf");
        let text = include_str!("../../../../tests/walks/bus.conf").replace("unix:path=RUN/bus", &address);
        std::fs::write(&config, text).expect("a file");
        let daemon = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--nopidfile", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn();
        let Ok(mut daemon) = daemon else { super::skip("there is no dbus-daemon") };
        let mut ready = String::new();
        BufReader::new(daemon.stdout.take().expect("its output")).read_line(&mut ready).expect("an address");
        Self { daemon, address }
    }

    fn connect(&self) -> Connection {
        Connection::connect_address(&self.address, TIMEOUT).expect("a connection")
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        _ = self.daemon.kill();
        _ = self.daemon.wait();
    }
}

/// Stands in for the desktop's, where programs say that they are there.
struct Registry {
    interface: &'static str,
    bus: String,
    program: Arc<OnceLock<Address>>,
}

impl Interface for Registry {
    fn name(&self) -> &'static str {
        self.interface
    }

    fn call(&self, _: &CallContext<'_>, member: &str, args: &mut Decoder<'_>) -> Result<EncodedBody, MethodError> {
        match member {
            "GetAddress" => Ok(EncodedBody::encode(&(self.bus.as_str(),))?),
            "Embed" => {
                args.align(8)?;
                let program = (args.read_str()?.to_owned(), args.read_object_path()?);
                _ = self.program.set(program);
                let desktop = ("org.a11y.atspi.Registry", ObjectPath::new("/org/a11y/atspi/accessible/root")?);
                Ok(EncodedBody::encode(&(desktop,))?)
            }
            other => Err(MethodError::unknown_method(other)),
        }
    }

    fn get_property(&self, name: &str) -> Option<Result<Value, MethodError>> {
        (name == "IsEnabled").then_some(Ok(Value::Bool(true)))
    }
}

struct Reader {
    connection: Connection,
    program: Arc<OnceLock<Address>>,
    _bus: Bus,
}

impl Reader {
    fn start() -> Self {
        let bus = Bus::start();
        let program = Arc::new(OnceLock::new());
        let registry = bus.connect();
        for (path, interface) in [
            ("/org/a11y/bus", "org.a11y.Bus"),
            ("/org/a11y/bus", "org.a11y.Status"),
            ("/org/a11y/atspi/accessible/root", "org.a11y.atspi.Socket"),
        ] {
            registry.serve_at(path, Registry { interface, bus: bus.address.clone(), program: program.clone() });
        }
        for name in ["org.a11y.Bus", "org.a11y.atspi.Registry"] {
            registry.request_name(name, 0, TIMEOUT).expect("the name");
        }
        std::thread::spawn(move || while registry.pump_incoming().is_ok() {});
        Self { connection: bus.connect(), program, _bus: bus }
    }

    fn ask<A: EncodeBody, R: DecodeBody>(&self, of: &Address, interface: &str, member: &str, args: &A) -> R {
        let interface = format!("org.a11y.atspi.{interface}");
        self.connection
            .call(Some(&of.0), of.1.as_str(), Some(&interface), member, args, TIMEOUT)
            .unwrap_or_else(|e| panic!("{member}: {e}"))
    }

    fn name(&self, of: &Address) -> String {
        let interface = "org.a11y.atspi.Accessible";
        self.connection.get_property(&of.0, of.1.as_str(), interface, "Name", TIMEOUT).expect("a name")
    }

    /// The windows of the program, once it said that it is there.
    fn windows(&self) -> Vec<Address> {
        self.program.get().map(|p| self.children(p)).unwrap_or_default()
    }

    fn children(&self, of: &Address) -> Vec<Address> {
        self.ask::<_, (Vec<Address>,)>(of, "Accessible", "GetChildren", &()).0
    }

    fn find(&self, name: &str) -> Address {
        let mut left = self.windows();
        while let Some(o) = left.pop() {
            if self.name(&o) == name {
                return o;
            }
            left.extend(self.children(&o));
        }
        panic!("nothing is called {name}")
    }
}

fn tree(text: &str) -> Rc<AccessTree> {
    let node = |id, role, name: &str| AccessNode {
        id,
        parent: (id > 1).then_some(1),
        role,
        name: name.into(),
        rect: dux_scene::Rect::new(0.0, 0.0, 300.0, 20.0 * id as f64),
        enabled: true,
        ..Default::default()
    };
    let nodes = vec![
        node(1, 0x09, "one"),
        AccessNode { actions: vec![AccessAction::Press], ..node(2, BUTTON, "Save") },
        AccessNode {
            value: text.into(),
            text_selection: Some((1, 3)),
            editable: true,
            focusable: true,
            focused: true,
            ..node(3, EDIT, "Title")
        },
    ];
    Rc::new(AccessTree { application_name: "Notes".into(), nodes, focus: Some(3), ..Default::default() })
}

fn is_read_and_acted_on(name: &str) {
    let v = Kept::default();
    let reader = Rc::new(Reader::start());
    let [there, read, press, select, edit, changed] = [(); 6].map(|()| reader.clone());
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            act(&v, "it has something to read", |_, v| *v.tree.borrow_mut() = Some(tree("hello"))),
            shown(&v),
            step("the window is there", move |_| there.windows().iter().any(|w| there.name(w) == "one")),
            step("its controls are read", move |_| {
                assert_eq!(read.name(read.program.get().unwrap()), "Notes");
                let (save, title) = (read.find("Save"), read.find("Title"));
                let role = |of| read.ask::<_, (u32,)>(of, "Accessible", "GetRole", &()).0;
                assert_eq!((role(&save), role(&title)), (ROLE_BUTTON, ROLE_ENTRY));
                assert_eq!(read.ask::<_, (String,)>(&title, "Text", "GetText", &(0, -1)).0, "hello");
                assert_eq!(read.ask::<_, (i32, i32)>(&title, "Text", "GetSelection", &(0,)), (1, 3));
                true
            }),
            step("presses", move |_| press.ask::<_, (bool,)>(&press.find("Save"), "Action", "DoAction", &(0,)).0),
            until(&v, "it is pressed", |_, v| {
                v.heard(&WindowEvent::AccessAction { node: 2, action: AccessAction::Press })
            }),
            step("selects", move |_| {
                select.ask::<_, (bool,)>(&select.find("Title"), "Text", "SetSelection", &(0, 2, 5)).0
            }),
            until(&v, "it is selected", |_, v| {
                v.heard(&WindowEvent::AccessAction { node: 3, action: AccessAction::Select(2, 5) })
            }),
            step("inserts only the requested UTF-16 prefix", move |_| {
                edit.ask::<_, (bool,)>(&edit.find("Title"), "EditableText", "InsertText", &(1, "é🤗bc", 3)).0
            }),
            until(&v, "the UI thread gets the range edit", |_, v| {
                v.heard(&WindowEvent::AccessAction {
                    node: 3,
                    action: AccessAction::Edit(AccessEdit::Insert(1, "é🤗".into())),
                })
            }),
            act(&v, "the text changes", |_, v| v.window().set_accessibility(tree("bye"))),
            step("and is read", move |_| {
                changed.ask::<_, (String,)>(&changed.find("Title"), "Text", "GetText", &(0, -1)).0 == "bye"
            }),
        ],
    );
}
