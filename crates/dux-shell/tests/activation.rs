//! Other applications get to take the focus: what is activated is told a token first, as in the original.
#![cfg(target_os = "linux")]
#[path = "../../dux-services/tests/common/mod.rs"]
mod common;
mod fake;
use common::dbus::{Mock, TIMEOUT, TestBus};
use dux_engine::Obj;
use dux_services::env::Env;
use std::rc::Rc;
use std::time::{Duration, Instant};

struct Shell(Obj);
impl Shell {
    fn new(bus: &TestBus, token: Option<&'static str>, body: &str) -> Self {
        let platform = fake::Fake::new(token.map(Into::into), None);
        Self(fake::shell(&platform, bus.env.clone(), body))
    }
    fn call(&self, function: &str) -> String {
        self.0.engine().invoke(&self.0, function, &[]).unwrap().unwrap().to_string()
    }
    fn until(&self, what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < TIMEOUT, "{what}");
            self.0.engine().poll();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
impl Drop for Shell {
    fn drop(&mut self) {
        self.0.destroy();
        self.0.engine().shut_down();
    }
}

fn tray(token: Option<&'static str>) -> Vec<String> {
    const ITEM: &str = "org.kde.StatusNotifierItem";
    let Some(bus) = TestBus::new() else { return Vec::new() };
    let shell = Shell::new(
        &bus,
        token,
        r#"import Quickshell.Services.SystemTray
        ShellRoot {
            function count() { return SystemTray.items.values.length }
            function act() { SystemTray.items.values[0].activate() }
        }"#,
    );
    shell.call("count");
    let app = Mock::new(&bus, "org.example.App");
    app.object("/StatusNotifierItem", ITEM, &[("Id", "app".into()), ("Status", "Active".into())]);
    app.accepts(ITEM, &["ProvideXdgActivationToken", "Activate"]);
    let app = app.start();
    app.call(
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "RegisterStatusNotifierItem",
        "org.example.App",
    );
    shell.until("the item", || shell.call("count") == "1");
    app.take_calls();
    shell.call("act");
    let mut calls = Vec::new();
    shell.until("the call", || {
        calls.append(&mut app.take_calls());
        calls.iter().any(|call| call.contains(" Activate"))
    });
    calls
}

#[test]
fn a_tray_item_gets_the_token_before_it_is_activated() {
    if TestBus::new().is_none() {
        return;
    }
    let calls = tray(Some("focus-1"));
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[0].contains("ProvideXdgActivationToken") && calls[0].contains("focus-1"), "{calls:?}");
    assert_eq!(tray(None).len(), 1);
}

#[test]
fn without_a_bus_the_tray_and_the_polkit_agent_say_so() {
    let nowhere = "unix:path=/nowhere";
    let env = Env::default().with("DBUS_SESSION_BUS_ADDRESS", nowhere).with("DBUS_SYSTEM_BUS_ADDRESS", nowhere);
    let body = r#"import Quickshell.Services.Polkit
        import Quickshell.Services.SystemTray
        ShellRoot {
            function count() { return SystemTray.items.values.length }
            PolkitAgent {}
        }"#;
    let shell = Shell(fake::config(&fake::Fake::new(None, None), env, body));
    let (logger, output) = common::logger();
    shell.0.engine().provide(Rc::new(logger));
    dux_shell::reload(&shell.0, None);
    shell.call("count");
    let mut said = String::new();
    shell.until("both warnings", || {
        said += &output.take();
        said.contains("StatusNotifier service will not work.") && said.contains("The polkit agent will not work.")
    });
}

#[test]
fn a_program_gets_the_token() {
    let Some(bus) = TestBus::new() else { return };
    let run = |token, name: &str, activation: bool| {
        let file = bus.dir.path().join(name);
        let command = r#"printf %s "$XDG_ACTIVATION_TOKEN/$DESKTOP_STARTUP_ID" > "$0.part"; mv "$0.part" "$0""#;
        let body = format!(
            "ShellRoot {{ function act() {{ Quickshell.execDetached({{ command: ['sh', '-c', {command:?}, {file:?}], \
             xdgActivation: {activation} }}) }} }}"
        );
        let shell = Shell::new(&bus, token, &body);
        shell.call("act");
        shell.until("the program", || file.exists());
        std::fs::read_to_string(file).unwrap()
    };
    assert_eq!(run(Some("focus-2"), "asked", true), "focus-2/focus-2");
    assert_eq!(run(Some("focus-2"), "not-asked", false), "/");
    assert_eq!(run(None, "none", true), "/");
}

/// What the application that sent a notification sees when its action is invoked.
#[test]
fn a_notification_sends_the_token_before_the_action() {
    use rune_dbus::MatchRule;
    const SERVICE: &str = "org.freedesktop.Notifications";
    let Some(bus) = TestBus::new() else { return };
    let shell = Shell::new(
        &bus,
        Some("focus-3"),
        r#"import Quickshell.Services.Notifications
        ShellRoot {
            NotificationServer { id: server; actionsSupported: true; onNotification: n => n.tracked = true }
            function count() { return server.trackedNotifications.values.length }
            function act() { server.trackedNotifications.values[0].actions[0].invoke() }
        }"#,
    );
    let app = bus.connect();
    shell.until("the server", || app.name_has_owner(SERVICE, TIMEOUT).unwrap());
    let signals = app.subscribe(MatchRule::signal().interface(SERVICE), TIMEOUT).unwrap();
    let sender = std::thread::spawn({
        let app = app.clone();
        move || {
            let body = ("app", 0u32, "", "Hello", "", vec!["open", "Open"], rune_dbus::VarDict::new(), -1i32);
            app.call::<_, u32>(Some(SERVICE), "/org/freedesktop/Notifications", Some(SERVICE), "Notify", &body, TIMEOUT)
        }
    });
    shell.until("the notification", || shell.call("count") == "1");
    sender.join().unwrap().unwrap();
    shell.call("act");
    let names: Vec<_> =
        (0..3).map(|_| app.wait_signal(signals, Some(TIMEOUT), None).unwrap().header.member.clone().unwrap()).collect();
    assert_eq!(names, ["ActivationToken", "ActionInvoked", "NotificationClosed"]);
}

#[test]
fn a_tray_submenu_can_request_its_own_layout() {
    use rune_dbus::{ObjectPath, Signature, Value};
    use std::collections::HashMap;

    const ITEM: &str = "org.kde.StatusNotifierItem";
    const MENU: &str = "com.canonical.dbusmenu";
    let Some(bus) = TestBus::new() else { return };
    let shell = Shell::new(
        &bus,
        None,
        r#"import Quickshell.Services.SystemTray
        ShellRoot {
            QsMenuOpener { id: root; menu: SystemTray.items.values[0]?.menu ?? null }
            QsMenuOpener { id: sub; menu: root.children.values[0] ?? null }
            function ready() { return !!sub.menu }
            function load() { sub.menu.updateLayout() }
            function action() { return sub.children.values[0]?.text ?? "" }
        }"#,
    );
    let app = Mock::new(&bus, "org.example.App");
    app.object(
        "/StatusNotifierItem",
        ITEM,
        &[("Id", "app".into()), ("Status", "Active".into()), ("Menu", ObjectPath::from_static("/Menu").into())],
    );
    app.object("/Menu", MENU, &[]);
    app.accepts(MENU, &["Event"]);
    app.method(MENU, "AboutToShow", |_, _| Ok((false,)));
    app.raw_method(MENU, "GetLayout", |_, args| {
        let row = |id: i32, name: &str, children| {
            let mut props = HashMap::from([("label".to_owned(), Value::from(name))]);
            if id == 1 {
                props.insert("children-display".into(), "submenu".into());
            }
            Value::Struct(vec![id.into(), props.into(), Value::Array(Signature::from_static("v"), children)])
        };
        let submenu = |children| row(1, "More", children);
        let layout = match args[0].as_i32() {
            Some(0) => row(0, "", vec![submenu(vec![])]),
            Some(1) => submenu(vec![row(2, "Open", vec![])]),
            other => panic!("unexpected menu {other:?}"),
        };
        Ok(common::dbus::encode_values(&[1u32.into(), layout]))
    });
    let app = app.start();
    app.call(
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "RegisterStatusNotifierItem",
        "org.example.App",
    );
    shell.until("the submenu", || shell.call("ready") == "true");
    assert_eq!(shell.call("action"), "");
    shell.call("load");
    shell.until("the action", || shell.call("action") == "Open");
}
