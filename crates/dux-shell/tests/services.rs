//! Exercise QML itself against private services, using the same bus as the Qt recordings.
#![cfg(target_os = "linux")]
#[path = "../../dux-services/tests/common/mod.rs"]
mod common;
mod fake;
use common::dbus::{Mock, Shell, TestBus, Transcript, settled};
use dux_engine::{Engine, Obj};
use fake::Files;
use rune_dbus::{Signature, Value};
use std::rc::Rc;

struct Qml(Obj);
impl Qml {
    fn new(bus: &TestBus, imports: &str, body: &str) -> Self {
        let text = format!("import QtQuick\nimport Quickshell\n{imports}\nShellRoot {{ id: root\n{body}\n}}");
        let engine = Engine::new(Files(text));
        engine.provide(Rc::new(dux_shell::ShellConfig { env: bus.env.clone(), ..Default::default() }));
        dux_quick::register(&engine);
        dux_shell::register(&engine);
        engine.on_warning(|w| panic!("{w}"));
        let o = engine.create("file:///shell.qml").unwrap();
        dux_shell::reload(&o, None);
        Self(o)
    }
}
impl Drop for Qml {
    fn drop(&mut self) {
        self.0.destroy();
        self.0.engine().shut_down();
    }
}
impl Shell for Qml {
    fn dump(&mut self) -> String {
        let e = self.0.engine();
        e.poll();
        e.invoke(&self.0, "dump", &[]).unwrap().unwrap().to_string()
    }
    fn run(&mut self, code: &str) {
        self.0.engine().invoke(&self.0, "run", &[dux_engine::Value::str(code)]).unwrap().unwrap();
    }
}

#[test]
fn profiles() {
    const NAME: &str = "org.freedesktop.UPower.PowerProfiles";
    const PATH: &str = "/org/freedesktop/UPower/PowerProfiles";
    let Some(bus) = TestBus::new() else { return };
    let mock = Mock::new(&bus, NAME);
    let list = |entries: Vec<Value>| Value::Array(Signature::from_static("a{sv}"), entries);
    let profile = |name: &str| {
        Value::Dict(Signature::from_static("s"), Signature::from_static("v"), vec![("Profile".into(), name.into())])
    };
    mock.object(
        PATH,
        NAME,
        &[
            ("ActiveProfile", "power-saver".into()),
            ("PerformanceDegraded", "".into()),
            ("Profiles", list(vec![profile("power-saver"), profile("balanced")])),
            ("ActiveProfileHolds", list(vec![])),
        ],
    );
    let mock = mock.start();
    let mut shell = Qml::new(
        &bus,
        "import Quickshell.Services.UPower",
        r#"
        function dump() {
            return [PowerProfile.toString(PowerProfiles.profile), PowerProfiles.hasPerformanceProfile,
                    PerformanceDegradationReason.toString(PowerProfiles.degradationReason)].join("|");
        }
        function run(code) {
            PowerProfiles.profile = code.endsWith("Balanced") ? PowerProfile.Balanced : PowerProfile.Performance;
        }
    "#,
    );
    let mut t = Transcript { shell: &mut shell, text: String::new() };
    t.step("start", &[&mock], || {});
    t.run("PowerProfiles.profile = PowerProfile.Performance", &[&mock]);
    t.run("PowerProfiles.profile = PowerProfile.Balanced", &[&mock]);
    let qt = include_str!("../../dux-services/tests/golden/power_profiles.txt");
    assert_eq!(t.text, qt.split("== changes").next().unwrap());
}

#[test]
fn player_lifetime() {
    let Some(bus) = TestBus::new() else { return };
    let name = "org.mpris.MediaPlayer2.test";
    let mock = Mock::new(&bus, name);
    let path = "/org/mpris/MediaPlayer2";
    let app = "org.mpris.MediaPlayer2";
    let player = "org.mpris.MediaPlayer2.Player";
    mock.object(path, app, &[("Identity", "Radio".into()), ("CanRaise", true.into()), ("CanQuit", false.into())]);
    mock.object(
        path,
        player,
        &[("CanControl", true.into()), ("PlaybackStatus", "Paused".into()), ("Volume", 0.5.into())],
    );
    mock.accepts(app, &["Raise"]);
    let mock = mock.start();
    let mut shell = Qml::new(
        &bus,
        "import Quickshell.Services.Mpris",
        r#"
        property var player: Mpris.players.values[0] ?? null
        function dump() { return player ? [player.identity, player.volume].join("|") : "empty" }
        function run(code) { player.raise() }
    "#,
    );
    assert_eq!(settled(&mut shell), "Radio|0.5");
    shell.run("raise");
    mock.set(path, player, &[("Volume", 0.75.into())]);
    assert_eq!(settled(&mut shell), "Radio|0.75");
    assert!(mock.take_calls().iter().any(|line| line.contains("Raise")));
    mock.disown(name);
    assert_eq!(settled(&mut shell), "empty");
}

#[test]
fn imports_without_services() {
    let Some(bus) = TestBus::new() else { return };
    let mut shell = Qml::new(
        &bus,
        r#"
        import Quickshell.Services.Mpris
        import Quickshell.Services.Notifications
        import Quickshell.Services.SystemTray
        import Quickshell.Services.UPower
        import Quickshell.Services.Pipewire
        import Quickshell.Services.Pam
        import Quickshell.Services.Greetd
        import Quickshell.Networking
        import Quickshell.Bluetooth
        import Quickshell.WindowManager
        import Quickshell.I3
        import Quickshell.Hyprland
    "#,
        r#"
        PamContext { id: pam }
        NotificationServer { id: server }
        function dump() {
            const models = [Mpris.players, SystemTray.items, UPower.devices, Pipewire.nodes,
                Bluetooth.adapters, Networking.devices, I3.workspaces, Hyprland.monitors, server.trackedNotifications];
            return [models.every(m => m.values.length === 0), WindowManager.windowsets.length,
                pam.active, Greetd.available, PwAudioChannel.toString(4098), PamResult.toString(PamResult.Success)].join("|");
        }
    "#,
    );
    assert_eq!(settled(&mut shell), "true|0|false|false|Aux 3|Success");
}

#[test]
fn private_pipewire() {
    use common::dbus::Running;
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let Some(bus) = TestBus::new() else { return };
    bus.dir.write(
        "home/.config/pipewire/pipewire.conf.d/test.conf",
        r#"
        context.objects = [
            { factory = adapter args = {
                factory.name = support.null-audio-sink
                node.name = test-sink
                node.description = "Test Sink"
                media.class = Audio/Sink
                audio.position = [ FL FR ]
                adapter.auto-port-config = { mode = dsp monitor = true position = preserve }
            } }
        ]
    "#,
    );
    let daemon = Command::new("pipewire").env_clear().envs(bus.env.iter()).stderr(Stdio::null()).spawn();
    let mut daemon = match daemon {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        other => Running(other.unwrap()),
    };
    let start = Instant::now();
    while !bus.dir.path().join("run/pipewire-0").exists() {
        assert!(daemon.0.try_wait().unwrap().is_none() && start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut shell = Qml::new(
        &bus,
        "import Quickshell.Services.Pipewire",
        r#"
        PwObjectTracker { id: tracker; objects: [] }
        PwNodeLinkTracker { id: links; node: sink }
        PwObjectTracker { objects: links.linkGroups }
        PwNodePeakMonitor { id: meter }
        property bool showLinks: false
        property var sink: Pipewire.nodes.values.find(n => n.name === "test-sink") ?? null
        function dump() {
            if (meter.node) return JSON.stringify([meter.node.name, meter.channels, meter.peak, meter.peaks,
                Pipewire.nodes.values.some(n => n.type === PwNodeType.AudioInStream)])
            if (showLinks) return JSON.stringify([links.linkGroups.length,
                links.linkGroups[0]?.target === sink, links.linkGroups[0]?.source === sink,
                Pipewire.linkGroups.values[0] === links.linkGroups[0]])
            if (!sink) return "waiting"
            return JSON.stringify([Pipewire.ready, sink.name, sink.type, sink.description, sink.nickname, sink.ready,
                sink.isSink, sink.isStream, sink.audio.muted, sink.audio.volume, sink.audio.channels, sink.audio.volumes])
        }
        function run(code) {
            if (code === "monitor") { meter.node = sink; return }
            if (code === "stop") { meter.enabled = false; return }
            if (code === "links") { meter.node = null; showLinks = true; return }
            if (code === "track") { tracker.objects = [sink]; return }
            sink.audio.volumes = [0.25, 0.75]
            sink.audio.volume = 1
            sink.audio.muted = true
        }
    "#,
    );
    // Recorded with dux-qt-runtime and the same isolated stereo sink.
    assert_eq!(settled(&mut shell), r#"[true,"test-sink",17,"Test Sink","",false,true,false,false,0,[],[]]"#);
    shell.run("track");
    assert_eq!(settled(&mut shell), r#"[true,"test-sink",17,"Test Sink","",true,true,false,false,1,[3,4],[1,1]]"#);
    shell.run("set");
    assert_eq!(settled(&mut shell), r#"[true,"test-sink",17,"Test Sink","",true,true,false,true,1,[3,4],[0.5,1.5]]"#);

    // No session manager connects the new monitor on this server.
    shell.run("monitor");
    assert_eq!(settled(&mut shell), r#"["test-sink",[],0,[],true]"#);
    shell.run("stop");
    assert_eq!(settled(&mut shell), r#"["test-sink",[],0,[],false]"#);
    let linked = Command::new("pw-link")
        .env_clear()
        .envs(bus.env.iter())
        .env("PIPEWIRE_REMOTE", bus.dir.path().join("run/pipewire-0"))
        .args(["test-sink:monitor_FL", "test-sink:playback_FR"])
        .status();
    if let Err(e) = &linked
        && e.kind() == std::io::ErrorKind::NotFound
    {
        return;
    }
    assert!(linked.unwrap().success());
    shell.run("links");
    assert_eq!(settled(&mut shell), "[1,true,true,true]");
}
