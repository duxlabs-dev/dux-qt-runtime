//! PipeWire against a server made up here. What the service should make of it was written down by the C++ runtime,
//! which can do so again:
//!
//! ```sh
//! DUX_QS=/path/to/dux-qt-runtime DUX_BLESS=1 cargo test -p dux-services --test pipewire -- --ignored
//! ```
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dux_services::model::{Key, Model};
use dux_services::pipewire::{
    Pipewire, PwEvent, PwLink, PwLinkGroup, PwNode, PwNodeType, PwPeakMonitor, PwPeaks, PwStatus,
};
use dux_services::service::noop_waker;
use serde_json::Value;

mod common;
#[path = "common/pipewire.rs"]
mod fake;
use common::dbus::{CppShell, Mock, Running, Shell, TestBus, Transcript, assert_golden};
use common::{crowded, goes_on, logger, until};
use fake::pod::{Pod, object};
use fake::{FakePipewire, Global, PROPS, ROUTE};

#[derive(Default)]
struct Copy {
    nodes: Model<PwNode>,
    links: Model<PwLink>,
    groups: Model<PwLinkGroup>,
    status: PwStatus,
}

struct RustShell {
    pipewire: Pipewire,
    copy: Copy,
    tracked: [Vec<Key>; 3],
}

impl RustShell {
    fn start(bus: &TestBus) -> Self {
        let pipewire = Pipewire::start(&bus.env, &logger().0, noop_waker());
        Self { pipewire, copy: Copy::default(), tracked: Default::default() }
    }

    fn boxed(bus: &TestBus) -> Box<dyn Shell> {
        Box::new(Self::start(bus))
    }

    fn update(&mut self) -> &Copy {
        for event in self.pipewire.drain() {
            match event {
                PwEvent::Node(event) => self.copy.nodes.apply(event),
                PwEvent::Link(event) => self.copy.links.apply(event),
                PwEvent::LinkGroup(event) => self.copy.groups.apply(event),
                PwEvent::Changed(change) => self.copy.status.apply(change),
            }
        }
        &self.copy
    }

    fn node(&self, id: &Value) -> Option<Key> {
        self.copy.nodes.find(|node| Some(node.id.into()) == id.as_u64())
    }

    fn id(&self, key: Option<Key>) -> Value {
        key.and_then(|key| self.copy.nodes.get(key)).map_or(Value::Null, |node| node.id.into())
    }
}

impl Shell for RustShell {
    fn dump(&mut self) -> String {
        self.update();
        let Copy { nodes, links, groups, status } = &self.copy;
        let id = |key| self.id(key);
        let defaults = [
            id(status.default_audio_sink),
            id(status.default_audio_source),
            id(status.default_configured_audio_sink),
            id(status.default_configured_audio_source),
        ];
        let mut lines = vec![format!("{} {}", status.ready, defaults.map(|id| id.to_string()).join(" "))];
        let mut nodes: Vec<_> = nodes.iter().map(|(_, node)| node).collect();
        nodes.sort_by_key(|node| node.id);
        for node in nodes {
            let properties: Vec<_> = node.properties.iter().map(|(key, value)| format!("{key}={value}")).collect();
            let head = [&node.id.to_string(), &node.name, &node.description, &node.nickname, node.node_type.name()];
            let is = |kind| node.node_type.contains(kind);
            let flags = [is(PwNodeType::SINK), is(PwNodeType::STREAM), node.ready].map(|flag| flag.to_string());
            lines.push(format!("N {}|{}|{}", head.join("|"), flags.join("|"), properties.join(",")));
            if node.is_audio() {
                let volumes: Vec<_> = node.volumes.iter().map(|volume| format!("{volume:.3}")).collect();
                let channels: Vec<_> = node.channels.iter().map(|channel| channel.name()).collect();
                let average = node.average_volume();
                lines.push(format!("  {}|{average:.3}|{}|{}", node.muted, volumes.join(","), channels.join(",")));
            }
        }
        let mut links: Vec<_> = links.iter().map(|(_, link)| link).collect();
        links.sort_by_key(|link| link.id);
        for link in links {
            lines.push(format!("L {}|{}|{}|{}", link.id, id(link.source), id(link.target), link.state.name()));
        }
        let mut groups: Vec<_> = groups
            .iter()
            .map(|(_, group)| format!("G {}|{}|{}", id(group.source), id(group.target), group.state.name()))
            .collect();
        groups.sort();
        lines.extend(groups);
        lines.join("\n")
    }

    /// `name(arguments)`, which are JSON.
    fn run(&mut self, command: &str) {
        self.update();
        let (name, arguments) = command.split_once('(').unwrap();
        let arguments: Vec<Value> =
            serde_json::from_str(&format!("[{}]", arguments.strip_suffix(')').unwrap())).unwrap();
        let (first, pipewire) = (&arguments[0], &self.pipewire);
        let list = || first.as_array().unwrap().iter();
        let number = |value: &Value| value.as_f64().unwrap() as f32;
        // The new ones first, so that what stays is not released.
        let mut replace = |kind: usize, new: Vec<Key>, track: fn(&Pipewire, Key), untrack: fn(&Pipewire, Key)| {
            new.iter().for_each(|key| track(pipewire, *key));
            std::mem::replace(&mut self.tracked[kind], new).into_iter().for_each(|key| untrack(pipewire, key));
        };
        match name {
            "track" => {
                let nodes = list().map(|id| self.copy.nodes.find(|node| Some(node.id.into()) == id.as_u64()).unwrap());
                replace(0, nodes.collect(), Pipewire::track_node, Pipewire::untrack_node);
            }
            "trackLinks" => {
                let links = list().map(|id| self.copy.links.find(|link| Some(link.id.into()) == id.as_u64()).unwrap());
                replace(1, links.collect(), Pipewire::track_link, Pipewire::untrack_link);
            }
            "trackGroups" => {
                let nodes = &self.copy.nodes;
                let id = |key: Option<Key>| key.and_then(|key| nodes.get(key)).map(|node| u64::from(node.id));
                let groups = list().map(|ids| {
                    let ids = (ids[0].as_u64(), ids[1].as_u64());
                    self.copy.groups.find(|group| (id(group.source), id(group.target)) == ids).unwrap()
                });
                replace(2, groups.collect(), Pipewire::track_link_group, Pipewire::untrack_link_group);
            }
            "mute" => pipewire.set_muted(self.node(first).unwrap(), arguments[1] == true),
            "volume" => pipewire.set_average_volume(self.node(first).unwrap(), number(&arguments[1])),
            "volumes" => {
                let volumes = arguments[1].as_array().unwrap().iter().map(number).collect();
                pipewire.set_volumes(self.node(first).unwrap(), volumes);
            }
            "sink" => pipewire.set_default_configured_audio_sink(self.node(first)),
            "source" => pipewire.set_default_configured_audio_source(self.node(first)),
            _ => panic!("{command}"),
        }
    }
}

const QML: &str = r#"
    PwObjectTracker { id: nodeTracker }
    PwObjectTracker { id: linkTracker }
    PwObjectTracker { id: groupTracker }
    function node(id) { return Pipewire.nodes.values.find(node => node.id === id) ?? null; }
    function track(ids) { nodeTracker.objects = ids.map(node); }
    function trackLinks(ids) { linkTracker.objects = ids.map(id => Pipewire.links.values.find(link => link.id === id)); }
    function trackGroups(ids) {
        groupTracker.objects = ids.map(([source, target]) => Pipewire.linkGroups.values.find(group =>
            group.source?.id === source && group.target?.id === target));
    }
    function mute(id, muted) { node(id).audio.muted = muted; }
    function volume(id, volume) { node(id).audio.volume = volume; }
    function volumes(id, volumes) { node(id).audio.volumes = volumes; }
    function sink(id) { Pipewire.preferredDefaultAudioSink = node(id); }
    function source(id) { Pipewire.preferredDefaultAudioSource = node(id); }
    function id(object) { return object ? object.id : "null"; }
    function dump() {
        const lines = [[Pipewire.ready, id(Pipewire.defaultAudioSink), id(Pipewire.defaultAudioSource),
            id(Pipewire.preferredDefaultAudioSink), id(Pipewire.preferredDefaultAudioSource)].join(" ")];
        const sorted = model => [...model.values].sort((a, b) => a.id - b.id);
        for (const n of sorted(Pipewire.nodes)) {
            lines.push("N " + [n.id, n.name, n.description, n.nickname, PwNodeType.toString(n.type), n.isSink, n.isStream,
                n.ready, Object.keys(n.properties).sort().map(key => key + "=" + n.properties[key]).join()].join("|"));
            if (n.audio) lines.push("  " + [n.audio.muted, n.audio.volume.toFixed(3),
                [...n.audio.volumes].map(volume => volume.toFixed(3)).join(),
                [...n.audio.channels].map(channel => PwAudioChannel.toString(channel)).join()].join("|"));
        }
        for (const l of sorted(Pipewire.links))
            lines.push("L " + [l.id, id(l.source), id(l.target), PwLinkState.toString(l.state)].join("|"));
        lines.push(...Pipewire.linkGroups.values.map(g =>
            "G " + [id(g.source), id(g.target), PwLinkState.toString(g.state)].join("|")).sort());
        return lines.join("\n");
    }
"#;

/// Volumes as PipeWire has them, of the front left channel and so on.
fn props(volumes: &[f32], channels: &[u32], mute: bool, step: Option<f32>) -> Pod {
    let mut properties = vec![
        (0x10003, Pod::Float(1.0)),
        (0x10004, Pod::Bool(mute)),
        (0x10008, Pod::Array(volumes.iter().map(|volume| Pod::Float(volume.powi(3))).collect())),
        (0x1000b, Pod::Array(channels.iter().copied().map(Pod::Id).collect())),
    ];
    properties.extend(step.map(|step| (0x1000a, Pod::Float(step))));
    object(0x40002, PROPS, properties)
}

fn route(index: i32, device: i32, props: Pod) -> Pod {
    let direction = Pod::Id(1);
    object(0x40009, ROUTE, [(1, Pod::Int(index)), (2, direction), (3, Pod::Int(device)), (10, props)])
}

fn named(name: &str, class: &str) -> Vec<(String, String)> {
    let pairs = [("node.name", name), ("media.class", class), ("object.serial", "123")];
    pairs.map(|(key, value)| (key.to_owned(), value.to_owned())).to_vec()
}

fn node(id: u32, name: &str, class: &str, more: &[(&str, &str)], info: &[(&str, &str)], props: Option<Pod>) -> Global {
    let base = named(name, class);
    let mut properties: Vec<(&str, &str)> = base.iter().map(|(key, value)| (&**key, &**value)).collect();
    properties.extend(more);
    Global::node(id, &properties, info, props)
}

const DEFAULT_SINK: &str = "default.audio.sink";
const JSON: &str = "Spa:String:JSON";

fn globals() -> Vec<(u32, Global)> {
    let stereo = [3, 4];
    let card = [("device.id", "30"), ("node.description", "Built-in Audio"), ("node.nick", "Speakers")];
    let mut metadata = Global::metadata("default");
    for (key, value) in [
        (DEFAULT_SINK, r#"{ "name": "alsa_output" }"#),
        ("default.audio.source", r#"{"name":"alsa_input"}"#),
        ("default.configured.audio.sink", r#"{ name = "headset" }"#),
    ] {
        metadata.metadata.push((key.into(), JSON.into(), value.into()));
    }
    vec![
        (30, Global::device(30, vec![route(4, 1, props(&[0.4, 0.4], &stereo, false, Some(0.01)))])),
        (31, metadata),
        (32, Global::metadata("settings")),
        (
            40,
            node(
                40,
                "alsa_output",
                "Audio/Sink",
                &card,
                &[("card.profile.device", "1"), ("k", "é")],
                Some(props(&[1.0, 1.0], &stereo, false, None)),
            ),
        ),
        (41, node(41, "alsa_input", "Audio/Source", &[], &[], Some(props(&[0.5], &[2], true, None)))),
        (42, node(42, "Firefox", "Stream/Output/Audio", &[], &[], Some(props(&[0.9, 0.7], &stereo, false, None)))),
        (43, node(43, "v4l2_input", "Video/Source", &[], &[], None)),
        (44, Global::node(44, &[("node.name", "Dummy-Driver")], &[], None)),
        (45, node(45, "meter", "Stream/Input/Audio", &[("media.category", "Monitor")], &[], None)),
        (50, Global::link(50, 42, 40, 4)),
        (51, Global::link(51, 42, 40, 4)),
        (52, Global::link(52, 41, 45, 3)),
    ]
}

/// A shell and the server it uses.
struct Scenario {
    server: FakePipewire,
    run_dir: PathBuf,
    shell: Box<dyn Shell>,
    text: String,
    _bus: TestBus,
}

type Start = dyn Fn(&TestBus) -> Box<dyn Shell>;

impl Scenario {
    fn new(start: &Start) -> Option<Self> {
        let bus = TestBus::new()?;
        let run_dir = bus.dir.path().join("run");
        let server = FakePipewire::start(&run_dir, globals());
        let mut scenario = Self { server, run_dir, shell: start(&bus), text: String::new(), _bus: bus };
        scenario.step("start", |_| {});
        Some(scenario)
    }

    fn note(&mut self, note: impl FnOnce(&mut Transcript)) {
        let mut transcript = Transcript { shell: &mut *self.shell, text: std::mem::take(&mut self.text) };
        note(&mut transcript);
        self.text = transcript.text + &self.server.requests();
    }

    fn step(&mut self, name: &str, action: impl FnOnce(&FakePipewire)) {
        action(&self.server);
        self.note(|transcript| transcript.step(name, &[], || {}));
    }

    fn run(&mut self, command: &str) {
        self.note(|transcript| transcript.run(command, &[]));
    }
}

fn nodes(start: &Start) {
    let Some(mut s) = Scenario::new(start) else { return };
    s.run("track([42, 43])");
    s.run("volume(42, 0.4)");
    s.run("volumes(42, [0.25, -1])");
    s.run("volumes(42, [0.25])");
    s.run("volume(42, 0)");
    s.run("volume(42, 0.5)");
    s.run("mute(42, true)");
    s.run("mute(42, true)");
    // Not tracked.
    s.run("mute(41, true)");
    s.run("volume(41, 0.5)");
    s.step("volumes from elsewhere", |server| {
        server.set_param(42, PROPS, vec![props(&[0.1, 0.2, 0.3], &[3, 4, 0x1001], false, None)]);
    });
    s.step("volumes without channels", |server| {
        server.set_param(42, PROPS, vec![props(&[0.1; 6], &[], false, None)]);
    });
    s.step("too few channels", |server| {
        server.set_param(42, PROPS, vec![props(&[0.2; 3], &[3, 4], false, None)]);
    });
    s.step("other properties", |server| {
        server.change(42, |global| global.info_properties.push(("media.name".into(), "Song".into())));
    });
    assert_golden("pipewire_nodes", &s.text);
}

fn devices(start: &Start) {
    let Some(mut s) = Scenario::new(start) else { return };
    let stereo = [3, 4];
    s.run("track([40, 41])");
    s.run("volumes(40, [0.5, 0.5])");
    s.run("volumes(40, [0.6, 0.6])");
    s.run("volumes(40, [0.7, 0.7])");
    let set_route = |server: &FakePipewire, volume: f32, mute| {
        server.set_param(30, ROUTE, vec![route(4, 1, props(&[volume; 2], &stereo, mute, Some(0.01)))])
    };
    s.step("the device answers", |server| set_route(server, 0.5, false));
    s.step("and again", |server| set_route(server, 0.7, false));
    s.run("volumes(40, [0.705, 0.7])");
    s.run("mute(40, true)");
    s.step("muted by the device", |server| set_route(server, 0.7, true));
    s.step("volumes of the node, which don't count", |server| {
        server.set_param(40, PROPS, vec![props(&[0.1, 0.1], &stereo, false, None)]);
    });
    s.step("another route", |server| {
        server.set_param(30, ROUTE, vec![route(7, 2, props(&[0.2, 0.2], &stereo, false, None))]);
    });
    s.run("volumes(40, [0.3, 0.3])");
    s.step("both routes", |server| {
        let routes =
            [route(7, 2, props(&[0.2; 2], &stereo, false, None)), route(5, 1, props(&[0.8; 2], &stereo, false, None))];
        server.set_param(30, ROUTE, routes.into());
    });
    s.run("volumes(40, [0.81, 0.8])");
    s.step("pro audio", |server| {
        server.change(40, |global| global.info_properties.push(("device.profile.pro".into(), "true".into())));
    });
    s.run("volumes(40, [0.9, 0.8])");
    s.run("track([])");
    s.run("track([40])");
    s.run("track([])");
    assert_golden("pipewire_devices", &s.text);
}

fn links(start: &Start) {
    let Some(mut s) = Scenario::new(start) else { return };
    s.run("trackLinks([52])");
    s.step("a link changes", |server| {
        server.change(52, |global| global.info[6] = Pod::Int(-2));
    });
    s.run("trackLinks([])");
    s.run("trackGroups([[41, 45]])");
    s.step("it is active", |server| {
        server.change(52, |global| global.info[6] = Pod::Int(4));
    });
    s.run("trackGroups([])");
    s.step("one of two links goes", |server| server.remove(51));
    s.step("both are gone", |server| server.remove(50));
    s.step("a new link", |server| server.add(53, Global::link(53, 42, 40, 0)));
    assert_golden("pipewire_links", &s.text);
}

fn defaults(start: &Start) {
    let Some(mut s) = Scenario::new(start) else { return };
    s.run("sink(42)");
    s.run("sink(40)");
    s.run("source(40)");
    s.run("source(41)");
    s.run("source(null)");
    // The C++ runtime doesn't look for another node with the name of this one.
    s.run("sink(null)");
    s.step("the default is replaced by one with its name", |server| {
        server.add(60, node(60, "alsa_output", "Audio/Sink", &[], &[], None));
        server.remove(40);
    });
    s.step("the default goes", |server| server.remove(60));
    s.step("and comes back", |server| server.add(61, node(61, "alsa_output", "Audio/Sink", &[], &[], None)));
    s.step("there is no default", |server| server.set_metadata(31, DEFAULT_SINK, JSON, "{}"));
    s.step("another default", |server| server.set_metadata(31, DEFAULT_SINK, JSON, r#"{"name":"nothing"}"#));
    s.step("which comes", |server| server.add(62, node(62, "nothing", "Audio/Sink", &[], &[], None)));
    assert_golden("pipewire_defaults", &s.text);
}

fn errors(start: &Start) {
    let Some(mut s) = Scenario::new(start) else { return };
    let run_dir = s.run_dir.clone();
    s.step("a ping", |server| server.core_event(2, vec![Pod::Int(7), Pod::Int(8)]));
    s.step("an error that isn't one", |server| {
        server.core_event(3, vec![Pod::Int(0), Pod::Int(1), Pod::Int(-2), Pod::String("no such thing".into())]);
    });
    s.step("a connection that is lost", |server| {
        server.hang_up();
        // Which is when it is there again.
        std::fs::write(run_dir.join("something"), "").unwrap();
    });
    s.run("track([42])");
    s.step("an error", |server| {
        server.core_event(3, vec![Pod::Int(0), Pod::Int(1), Pod::Int(-5), Pod::String("broken".into())]);
        std::fs::write(run_dir.join("something else"), "").unwrap();
    });
    assert_golden("pipewire_errors", &s.text);
}

#[test]
fn pipewire_nodes() {
    nodes(&RustShell::boxed);
}

#[test]
#[ignore = "needs the C++ runtime"]
fn pipewire_nodes_cpp() {
    nodes(&cpp);
}

#[test]
fn pipewire_devices() {
    devices(&RustShell::boxed);
}

#[test]
#[ignore = "needs the C++ runtime"]
fn pipewire_devices_cpp() {
    devices(&cpp);
}

#[test]
fn pipewire_links() {
    links(&RustShell::boxed);
}

#[test]
#[ignore = "needs the C++ runtime"]
fn pipewire_links_cpp() {
    links(&cpp);
}

#[test]
fn pipewire_defaults() {
    defaults(&RustShell::boxed);
}

#[test]
#[ignore = "needs the C++ runtime"]
fn pipewire_defaults_cpp() {
    defaults(&cpp);
}

#[test]
fn pipewire_errors() {
    errors(&RustShell::boxed);
}

#[test]
#[ignore = "needs the C++ runtime"]
fn pipewire_errors_cpp() {
    errors(&cpp);
}

fn cpp(bus: &TestBus) -> Box<dyn Shell> {
    Box::new(CppShell::start(bus, "import Quickshell.Services.Pipewire", QML))
}

/// The C++ runtime forgets the choice when the node is replaced, unless the new one comes after the old one went.
#[test]
fn a_configured_default_is_found_again() {
    let Some(bus) = TestBus::new() else { return };
    let server = FakePipewire::start(&bus.dir.path().join("run"), globals());
    let mut shell = RustShell::start(&bus);
    until("ready", || shell.update().status.ready);
    shell.run("sink(40)");
    until("chosen", || shell.update().status.default_configured_audio_sink.is_some());
    server.add(60, node(60, "alsa_output", "Audio/Sink", &[], &[], None));
    server.remove(40);
    until("replaced", || {
        let status = &shell.update().status;
        let (default, configured) = (status.default_audio_sink, status.default_configured_audio_sink);
        [default, configured].map(|key| shell.id(key)) == [60, 60]
    });
}

/// It is connected to within moments, not after a while.
#[test]
fn a_server_may_come_later() {
    let Some(bus) = TestBus::new() else { return };
    let mut shell = RustShell::start(&bus);
    std::thread::sleep(Duration::from_millis(300));
    assert!(shell.update().nodes.is_empty());
    let start = Instant::now();
    let _server = FakePipewire::start(&bus.dir.path().join("run"), globals());
    until("ready", || shell.update().status.ready);
    assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
}

/// Also one that was asked for by name, which isn't waited for when it is missing.
#[test]
fn a_server_that_hangs_holds_up_nothing_else_and_is_connected_to_later() {
    let Some(bus) = TestBus::new() else { return };
    let path = bus.dir.path().join("run/pipewire-0");
    for env in [bus.env.clone(), bus.env.with("PIPEWIRE_REMOTE", path.to_str().unwrap())] {
        let (listener, _waiting) = crowded(&path);
        let _pipewire = Pipewire::start(&env, &logger().0, noop_waker());
        assert!(goes_on(&env));
        listener.accept().unwrap();
        listener.set_nonblocking(true).unwrap();
        until("connected", || listener.accept().is_ok());
        std::fs::remove_file(&path).unwrap();
    }
}

/// The state is that of another link once the first is gone.
#[test]
fn a_group_follows_another_link_when_one_goes() {
    let Some(bus) = TestBus::new() else { return };
    let server = FakePipewire::start(&bus.dir.path().join("run"), globals());
    let mut shell = RustShell::start(&bus);
    until("ready", || shell.update().status.ready);
    shell.run("trackGroups([[42, 40]])");
    let state =
        |shell: &mut RustShell| shell.update().groups.iter().map(|(_, group)| group.state.name()).collect::<Vec<_>>();
    until("active", || state(&mut shell) == ["active", "unlinked"]);
    server.remove(50);
    until("the other", || shell.update().links.len() == 2);
    until("still active", || state(&mut shell) == ["active", "unlinked"]);
    server.remove(51);
    until("gone", || state(&mut shell) == ["unlinked"]);
    shell.run("trackGroups([])");
    server.add(54, Global::link(54, 42, 40, 3));
    until("a new one", || shell.update().groups.len() == 2);
    shell.run("trackGroups([[42, 40]])");
    until("paused", || state(&mut shell) == ["unlinked", "paused"]);
}

const REAL_CONFIG: &str = r#"
context.properties = { core.daemon = true core.name = pipewire-0 default.clock.min-quantum = 1024 }
context.spa-libs = { audio.convert.* = audioconvert/libspa-audioconvert support.* = support/libspa-support }
context.modules = [
  { name = libpipewire-module-protocol-native }
  { name = libpipewire-module-metadata }
  { name = libpipewire-module-spa-node-factory }
  { name = libpipewire-module-client-node }
  { name = libpipewire-module-access }
  { name = libpipewire-module-adapter }
  { name = libpipewire-module-link-factory }
]
context.objects = [
  { factory = spa-node-factory args = {
      factory.name = support.node.driver node.name = Driver node.group = pipewire.dummy priority.driver = 20000 } }
  { factory = adapter args = {
      factory.name = support.null-audio-sink node.name = sink media.class = Audio/Sink audio.position = [ FL FR ] object.linger = true } }
]
"#;

/// A PipeWire of its own with a sink that nobody hears. There is no session manager, whose work the test does.
struct RealPipewire {
    bus: TestBus,
    _daemon: Running,
}

impl RealPipewire {
    /// None if there is no PipeWire here.
    fn start() -> Option<Self> {
        let bus = TestBus::new()?;
        let config = bus.dir.write("pipewire.conf", REAL_CONFIG);
        let daemon = Command::new("pipewire").arg("-c").arg(config).envs(bus.env.iter()).stderr(Stdio::null()).spawn();
        let Ok(daemon) = daemon else {
            eprintln!("skipped: there is no pipewire");
            return None;
        };
        let daemon = Running(daemon);
        until("a socket", || bus.dir.path().join("run/pipewire-0").exists());
        let real = Self { bus, _daemon: daemon };
        let mut sink = Value::Null;
        until("the sink", || {
            sink = real.node("node.name", &"sink".into()).unwrap_or_default();
            sink["info"]["params"]["EnumPortConfig"].is_array()
        });
        real.split(&sink, "Input", "true");
        Some(real)
    }

    /// Gives a node a port for each channel.
    fn split(&self, node: &Value, direction: &str, monitor: &str) {
        let config = format!(
            "{{ direction: {direction}, mode: dsp, monitor: {monitor}, format: {{ mediaType: audio, \
             mediaSubtype: raw, format: F32P, rate: 48000, channels: 2, position: [ FL, FR ] }} }}"
        );
        let id = node["id"].to_string();
        assert!(self.command("pw-cli", &["s", &id, "PortConfig", &config]).output().unwrap().status.success());
    }

    fn command(&self, program: &str, arguments: &[&str]) -> Command {
        let mut command = Command::new(program);
        command.args(arguments).envs(self.bus.env.iter()).stderr(Stdio::null());
        command
    }

    /// The node that has this property.
    fn node(&self, name: &str, value: &Value) -> Option<Value> {
        let output = self.command("pw-dump", &[]).output().unwrap().stdout;
        let objects: Value = serde_json::from_slice(&output).ok()?;
        objects.as_array()?.iter().find(|object| object["info"]["props"][name] == *value).cloned()
    }

    /// Has a stream take the channels of the sink, and connects its ports.
    fn configure(&self, property: &str, value: &Value, direction: &str) {
        let mut node = Value::Null;
        until("the stream", || {
            node = self.node(property, value).unwrap_or_default();
            node["info"]["params"]["PortConfig"].is_array()
        });
        self.split(&node, direction, "false");
        for channel in ["FL", "FR"] {
            let stream =
                |name: &str| format!("{}:{name}_{channel}", node["info"]["props"]["node.name"].as_str().unwrap());
            let (from, to) = match direction {
                "Input" => (format!("sink:monitor_{channel}"), stream("input")),
                _ => (stream("output"), format!("sink:playback_{channel}")),
            };
            until("a link", || self.command("pw-link", &[&from, &to]).output().unwrap().status.success());
        }
    }
}

/// A sine of 480 Hz at 48 kHz, in 16 bits, which is a whole number of periods in any part of the graph's size.
fn tone(levels: [f32; 2]) -> Vec<u8> {
    let samples = (0..48000 * 20).flat_map(|at| {
        let phase = (at % 100) as f32 / 100.0 * std::f32::consts::TAU;
        levels.map(|level| (level * 32768.0 * phase.sin()).round() as i16)
    });
    let data: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
    let size = |more: usize| ((data.len() + more) as u32).to_le_bytes();
    let head: [&[u8]; 7] = [
        b"RIFF",
        &size(36),
        b"WAVEfmt \x10\0\0\0\x01\0\x02\0",
        &48000_u32.to_le_bytes(),
        &(48000_u32 * 4).to_le_bytes(),
        b"\x04\0\x10\0data",
        &size(0),
    ];
    [head.concat(), data].concat()
}

struct PeakShell {
    shell: RustShell,
    tracked: bool,
    monitor: Option<PwPeakMonitor>,
    peaks: PwPeaks,
}

impl Shell for PeakShell {
    fn dump(&mut self) -> String {
        let Copy { nodes, .. } = self.shell.update();
        let sink = nodes.find(|node| node.name == "sink");
        // The C++ monitor binds its node even while it is off.
        let volumes = sink.and_then(|sink| nodes.get(sink)).map_or(0, |sink| sink.volumes.len());
        if let Some(sink) = sink.filter(|_| !self.tracked) {
            self.shell.pipewire.track_node(sink);
            self.tracked = true;
        }
        for change in self.monitor.iter().flat_map(PwPeakMonitor::drain) {
            self.peaks.apply(change);
        }
        let PwPeaks { channels, peaks, peak } = &self.peaks;
        let channels: Vec<_> = channels.iter().map(|channel| channel.name()).collect();
        let peaks: Vec<_> = peaks.iter().map(|peak| format!("{peak:.3}")).collect();
        format!("{volumes}|{}|{}|{peak:.3}", channels.join(","), peaks.join(","))
    }

    fn run(&mut self, command: &str) {
        self.shell.update();
        let sink = self.shell.copy.nodes.find(|node| node.name == "sink").unwrap();
        let pipewire = &self.shell.pipewire;
        match command {
            "start()" => self.monitor = Some(pipewire.monitor_peaks(sink, noop_waker())),
            "half()" => pipewire.set_volumes(sink, vec![0.5, 0.5]),
            "stop()" => (self.monitor, self.peaks) = (None, PwPeaks::default()),
            _ => panic!("{command}"),
        }
    }
}

const PEAK_QML: &str = r#"
    property var sink: Pipewire.nodes.values.find(node => node.name === "sink") ?? null
    PwObjectTracker { id: tracker }
    PwNodePeakMonitor { id: monitor; enabled: false; node: root.sink }
    function start() { tracker.objects = [sink]; monitor.enabled = true; }
    function half() { sink.audio.volumes = [0.5, 0.5]; }
    function stop() { monitor.enabled = false; }
    function dump() {
        return [sink?.audio.volumes.length ?? 0, monitor.channels.map(channel => PwAudioChannel.toString(channel)).join(),
            monitor.peaks.map(peak => peak.toFixed(3)).join(), monitor.peak.toFixed(3)].join("|");
    }
"#;

fn peaks(start: &Start) {
    let Some(real) = RealPipewire::start() else { return };
    let sound = real.bus.dir.write("tone.wav", tone([0.5, 0.125]));
    let mut shell = start(&real.bus);
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    t.step("nothing", &[], || {});
    t.run("start()", &[]);
    t.step("linked", &[], || real.configure("stream.monitor", &true.into(), "Input"));
    let play = || Running(real.command("pw-cat", &["-p", "--target", "0", sound.to_str().unwrap()]).spawn().unwrap());
    let playing = play();
    t.step("a tone", &[], || real.configure("media.role", &"Music".into(), "Output"));
    t.run("half()", &[]);
    drop(playing);
    t.step("silence", &[], || {});
    let _playing = play();
    t.step("another tone", &[], || real.configure("media.role", &"Music".into(), "Output"));
    t.run("stop()", &[]);
    until("no stream", || real.node("stream.monitor", &true.into()).is_none());
    assert_golden("pipewire_peaks", &t.text);
}

#[test]
fn pipewire_peaks() {
    peaks(&|bus| {
        Box::new(PeakShell { shell: RustShell::start(bus), tracked: false, monitor: None, peaks: PwPeaks::default() })
    });
}

#[test]
#[ignore = "needs the C++ runtime"]
fn pipewire_peaks_cpp() {
    peaks(&|bus| Box::new(CppShell::start(bus, "import Quickshell.Services.Pipewire", PEAK_QML)));
}

/// Which RealtimeKit may ask for: the thread stays bounded, and names itself and its process.
#[test]
fn peaks_ask_for_realtime_priority() {
    const NAME: &str = "org.freedesktop.RealtimeKit1";
    let Some(real) = RealPipewire::start() else { return };
    let asked = Arc::new(Mutex::new(None));
    let kit = Mock::new(&real.bus, NAME);
    let properties =
        [("RTTimeUSecMax", rune_dbus::Value::I64(150_000)), ("MaxRealtimePriority", rune_dbus::Value::I32(12))];
    kit.object("/org/freedesktop/RealtimeKit1", NAME, &properties);
    kit.method(NAME, "MakeThreadRealtimeWithPID", {
        let asked = asked.clone();
        move |_, arguments| {
            *asked.lock().unwrap() = Some(arguments.to_vec());
            Ok(())
        }
    });
    let _kit = kit.start();
    let mut shell =
        PeakShell { shell: RustShell::start(&real.bus), tracked: false, monitor: None, peaks: PwPeaks::default() };
    until("the sink", || shell.dump().starts_with('2'));
    shell.run("start()");
    until("a request", || asked.lock().unwrap().is_some());
    let asked = asked.lock().unwrap().take().unwrap();
    let [rune_dbus::Value::U64(process), rune_dbus::Value::U64(thread), rune_dbus::Value::U32(12)] = asked[..] else {
        panic!("{asked:?}")
    };
    assert_eq!(process, u64::from(std::process::id()));
    assert!(std::path::Path::new(&format!("/proc/{process}/task/{thread}")).exists());
    let limit = rustix::process::getrlimit(rustix::process::Resource::Rttime);
    assert_eq!(limit.maximum, Some(150_000));
}

#[test]
fn repeated_hangups_replace_the_graph() {
    let Some(bus) = TestBus::new() else { return };
    let server = FakePipewire::start(&bus.dir.path().join("run"), globals());
    let mut shell = RustShell::start(&bus);
    until("ready", || shell.update().status.ready);
    let initial = (shell.copy.nodes.len(), shell.copy.links.len());
    assert_ne!(initial.0, 0);
    for _ in 0..3 {
        let first = shell.copy.nodes.iter().next().unwrap().0;
        server.hang_up();
        until("replacement graph", || {
            let copy = shell.update();
            copy.status.ready && copy.nodes.get(first).is_none() && (copy.nodes.len(), copy.links.len()) == initial
        });
    }
}
