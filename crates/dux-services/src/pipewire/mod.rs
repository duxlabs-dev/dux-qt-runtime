//! The nodes, links and volumes of PipeWire, over its own protocol.
//!
//! Ported from src/services/pipewire of dux-qt-runtime (LGPL-3.0-only). The protocol is that of PipeWire's
//! module-protocol-native.
//!
//! Only what is tracked is asked for its state: a node that isn't has no properties, volumes or channels, and a link no
//! state.

mod audio;
mod connection;
mod graph;
mod peak;
mod pod;
mod realtime;
mod shm;

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;

pub use self::audio::PwAudioChannel;
use self::audio::{Volumes, average, mute_pod, volumes_pod};
use self::connection::{Message, Remote, json_strings, send};
use self::peak::Listener;
pub use self::peak::{PwPeakMonitor, PwPeaks, PwPeaksChange};
use self::pod::{Fields, Pod, dict, object, string, uint};
use crate::env::Env;
use crate::io::Io;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::model::{Key, Model, ModelEvent};
use crate::service::{EventSender, Waker, channel, named_enum, observed};
use crate::worker::{Connection, Following, Tasks, Worker, follow, start};

const LOOP: Category = Category::new("quickshell.service.pipewire.loop", Level::Warning);
const CONNECTION: Category = Category::new("quickshell.service.pipewire.connection", Level::Warning);
const REGISTRY: Category = Category::new("quickshell.service.pipewire.registry", Level::Warning);
const NODE: Category = Category::new("quickshell.service.pipewire.node", Level::Warning);
const DEVICE: Category = Category::new("quickshell.service.pipewire.device", Level::Warning);
const LINK: Category = Category::new("quickshell.service.pipewire.link", Level::Warning);
const PEAK: Category = Category::new("quickshell.service.pipewire.peak", Level::Warning);
const DEFAULTS: Category = Category::new("quickshell.service.pipewire.defaults", Level::Warning);

const CORE: u32 = 0;
const CLIENT: u32 = 1;
/// No object, or all of something.
const ANY: u32 = u32::MAX;

/// The version of all interfaces used here but the core's.
const VERSION: i32 = 3;
const CORE_VERSION: i32 = 4;

mod method {
    pub const HELLO: u32 = 1;
    pub const SYNC: u32 = 2;
    pub const PONG: u32 = 3;
    pub const ERROR: u32 = 4;
    pub const GET_REGISTRY: u32 = 5;
    pub const CREATE_OBJECT: u32 = 6;
    pub const DESTROY: u32 = 7;
    pub const UPDATE_CLIENT_PROPERTIES: u32 = 2;
    pub const BIND: u32 = 1;
    pub const ENUM_PARAMS: u32 = 2;
    pub const SET_PARAM: u32 = 3;
    pub const SET_METADATA: u32 = 1;
}

const PARAM_PROPS: u32 = 2;
const PARAM_ROUTE: u32 = 13;
/// A parameter that can be both read and written.
const READ_WRITE: u32 = 6;

const ROUTE: u32 = 0x40009;
const ROUTE_INDEX: u32 = 1;
const ROUTE_DEVICE: u32 = 3;
const ROUTE_PROPS: u32 = 10;
const ROUTE_SAVE: u32 = 13;

/// What a node is, as the flags of `PwNodeType` in QML.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PwNodeType(pub u8);

impl PwNodeType {
    pub const UNTRACKED: Self = Self(0);
    pub const AUDIO: Self = Self(0b1);
    pub const VIDEO: Self = Self(0b10);
    pub const STREAM: Self = Self(0b100);
    pub const SOURCE: Self = Self(0b1000);
    pub const SINK: Self = Self(0b10000);
    pub const AUDIO_SINK: Self = Self(0b10001);
    pub const AUDIO_SOURCE: Self = Self(0b01001);
    pub const AUDIO_DUPLEX: Self = Self(0b11001);
    pub const AUDIO_OUT_STREAM: Self = Self(0b10101);
    pub const AUDIO_IN_STREAM: Self = Self(0b01101);
    pub const VIDEO_SOURCE: Self = Self(0b01010);
    pub const VIDEO_SINK: Self = Self(0b10010);

    /// Whether it has all of these flags.
    pub fn contains(self, flags: Self) -> bool {
        self.0 & flags.0 == flags.0
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::VIDEO_SOURCE => "VideoSource",
            Self::VIDEO_SINK => "VideoSink",
            Self::AUDIO_SOURCE => "AudioSource",
            Self::AUDIO_SINK => "AudioSink",
            Self::AUDIO_DUPLEX => "AudioDuplex",
            Self::AUDIO_OUT_STREAM => "AudioOutStream",
            Self::AUDIO_IN_STREAM => "AudioInStream",
            Self::UNTRACKED => "Untracked",
            _ => "Invalid",
        }
    }

    fn of_media_class(class: &str) -> Self {
        match class {
            "Audio/Sink" => Self::AUDIO_SINK,
            "Audio/Source" => Self::AUDIO_SOURCE,
            "Audio/Duplex" => Self::AUDIO_DUPLEX,
            "Stream/Output/Audio" => Self::AUDIO_OUT_STREAM,
            "Stream/Input/Audio" => Self::AUDIO_IN_STREAM,
            "Video/Sink" => Self::VIDEO_SINK,
            "Video/Source" => Self::VIDEO_SOURCE,
            _ => Self::UNTRACKED,
        }
    }
}

named_enum! {
    pub enum PwLinkState: i32 {
        Error = -2 => "error",
        Unlinked = -1 => "unlinked",
        Init = 0 => "init",
        Negotiating = 1 => "negotiating",
        Allocating = 2 => "allocating",
        Paused = 3 => "paused",
        Active = 4 => "active",
    }
}

observed! {
    pub struct PwNode / PwNodeChange {
        id / Id: u32 = 0,
        name / Name: String = String::new(),
        description / Description: String = String::new(),
        nickname / Nickname: String = String::new(),
        node_type / Type: PwNodeType = PwNodeType::UNTRACKED,
        /// Whether it only watches others, like a volume meter.
        is_monitor / IsMonitor: bool = false,
        /// Whether what follows is known. It is only while the node is tracked.
        ready / Ready: bool = false,
        properties / Properties: BTreeMap<String, String> = BTreeMap::new(),
        /// Only an audio node has this and what follows.
        muted / Muted: bool = false,
        /// As many as there are volumes.
        channels / Channels: Vec<PwAudioChannel> = Vec::new(),
        volumes / Volumes: Vec<f32> = Vec::new(),
    }
}

impl PwNode {
    pub fn is_audio(&self) -> bool {
        self.node_type.contains(PwNodeType::AUDIO)
    }

    pub fn average_volume(&self) -> f32 {
        average(&self.volumes)
    }
}

observed! {
    pub struct PwLink / PwLinkChange {
        id / Id: u32 = 0,
        source / Source: Option<Key> = None,
        target / Target: Option<Key> = None,
        state / State: PwLinkState = PwLinkState::Unlinked,
    }
}

observed! {
    /// All links from one node to another.
    pub struct PwLinkGroup / PwLinkGroupChange {
        source / Source: Option<Key> = None,
        target / Target: Option<Key> = None,
        /// That of one of the links.
        state / State: PwLinkState = PwLinkState::Unlinked,
    }
}

observed! {
    pub struct PwStatus / PwStatusChange {
        /// Whether everything that existed at the start is known.
        ready / Ready: bool = false,
        default_audio_sink / DefaultAudioSink: Option<Key> = None,
        default_audio_source / DefaultAudioSource: Option<Key> = None,
        default_configured_audio_sink / DefaultConfiguredAudioSink: Option<Key> = None,
        default_configured_audio_source / DefaultConfiguredAudioSource: Option<Key> = None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PwEvent {
    Node(ModelEvent<PwNode>),
    Link(ModelEvent<PwLink>),
    LinkGroup(ModelEvent<PwLinkGroup>),
    Changed(PwStatusChange),
}

/// The service, until dropped. It connects when there is a server, and again when that was restarted.
pub struct Pipewire {
    worker: Option<Worker<Service>>,
    events: Receiver<PwEvent>,
    next_monitor: AtomicU64,
}

impl Pipewire {
    pub fn start(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let (remote, own, env, log) = (Remote::new(env), env.io().clone(), env.clone(), logger.clone());
        let init = move |io: &Io, tasks: &Tasks<Service>| {
            let peer = connection::Server::new(remote, io);
            let following = follow(io, tasks, peer, None, Service::opened, Service::received, Service::closed);
            if let Err(error) = &following {
                log!(log, CONNECTION, Critical, "Could not start: {error}");
            }
            let program = std::env::current_exe().unwrap_or_default();
            Service {
                env,
                logger: log,
                tasks: tasks.clone(),
                _following: following.ok(),
                program: program.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                events: sender,
                server: None,
                was_connected: false,
                nodes: Model::default(),
                links: Model::default(),
                groups: Model::default(),
                status: PwStatus::default(),
                known: Default::default(),
                relinked: false,
                listeners: BTreeMap::new(),
            }
        };
        let worker = start(&own, logger, &CONNECTION, init, Service::settle);
        Self { worker, events, next_monitor: AtomicU64::new(0) }
    }

    pub fn drain(&self) -> impl Iterator<Item = PwEvent> {
        self.events.try_iter()
    }

    /// Watches how loud an audio node is, until the monitor is dropped. When the node goes there are no more peaks.
    pub fn monitor_peaks(&self, node: Key, waker: Waker) -> PwPeakMonitor {
        let (sender, events) = peak::channel(waker);
        let id = self.next_monitor.fetch_add(1, Ordering::Relaxed);
        self.run(move |state| state.start_peaks(id, node, sender));
        PwPeakMonitor::new(self.worker.as_ref().map(Worker::tasks), id, events)
    }

    fn run(&self, command: impl FnOnce(&mut Service) + Send + 'static) {
        if let Some(worker) = &self.worker {
            worker.run(command);
        }
    }

    /// Follows the state of a node until it was untracked as many times as it was tracked.
    pub fn track_node(&self, node: Key) {
        self.run(move |state| state.with_node(node, Service::ref_node));
    }

    pub fn untrack_node(&self, node: Key) {
        self.run(move |state| state.with_node(node, Service::unref_node));
    }

    /// As [`Self::track_node`].
    pub fn track_link(&self, link: Key) {
        self.run(move |state| state.with_link(link, Service::ref_link));
    }

    pub fn untrack_link(&self, link: Key) {
        self.run(move |state| state.with_link(link, Service::unref_link));
    }

    /// As [`Self::track_node`].
    pub fn track_link_group(&self, group: Key) {
        self.run(move |state| state.track_group(group, true));
    }

    pub fn untrack_link_group(&self, group: Key) {
        self.run(move |state| state.track_group(group, false));
    }

    /// The node has to be tracked, as for all that sets something of one.
    pub fn set_muted(&self, node: Key, muted: bool) {
        self.run(move |state| state.with_node(node, |state, id| state.set_muted(id, muted)));
    }

    /// One for each channel. 1 is as loud as the source.
    pub fn set_volumes(&self, node: Key, volumes: Vec<f32>) {
        self.run(move |state| state.with_node(node, |state, id| state.set_volumes(id, &volumes)));
    }

    /// Keeps the balance of the channels.
    pub fn set_average_volume(&self, node: Key, volume: f32) {
        self.run(move |state| {
            let volumes = state.nodes.get(node).map(|node| scaled(&node.volumes, volume)).unwrap_or_default();
            state.with_node(node, |state, id| state.set_volumes(id, &volumes));
        });
    }

    /// None leaves the choice to the session manager.
    pub fn set_default_configured_audio_sink(&self, node: Option<Key>) {
        self.run(move |state| state.set_configured(ConfiguredDefault::Sink, node));
    }

    /// None leaves the choice to the session manager.
    pub fn set_default_configured_audio_source(&self, node: Option<Key>) {
        self.run(move |state| state.set_configured(ConfiguredDefault::Source, node));
    }
}

fn scaled(volumes: &[f32], volume: f32) -> Vec<f32> {
    let old = average(volumes);
    let factor = if old == 0.0 { 0.0 } else { volume / old };
    volumes.iter().map(|old| if factor == 0.0 { volume } else { old * factor }).collect()
}

/// What an id of this client's stands for.
#[derive(Clone, Copy, Debug)]
enum Proxy {
    Other,
    Registry,
    Node(u32),
    Device(u32),
    Link(u32),
    Metadata(u32),
    /// The node of a peak monitor.
    Peaks(u64),
}

/// What is waited for with a sync.
enum Sync {
    Globals,
    Bindings,
    Node(u32),
    Device(u32),
}

struct Node {
    key: Key,
    /// Its number that is never used again.
    serial: Option<u64>,
    refs: u32,
    proxy: Option<u32>,
    device: Option<u32>,
    syncing: bool,
    pro_audio: bool,
    /// Which of the device's routes it is on.
    route_device: Option<i32>,
    volume_step: Option<f32>,
    server_volumes: Vec<f32>,
    /// What was last sent to the device.
    device_volumes: Vec<f32>,
    /// What is sent once the device has answered.
    waiting_volumes: Vec<f32>,
}

#[derive(Default)]
struct Device {
    refs: u32,
    proxy: Option<u32>,
    /// Those of the routes that are being listed.
    staging: Vec<i32>,
    route_indexes: BTreeMap<i32, i32>,
    route_volumes: BTreeMap<i32, Volumes>,
    responded: bool,
    waiting: bool,
}

struct Link {
    key: Key,
    refs: u32,
    proxy: Option<u32>,
    output: u32,
    input: u32,
}

struct Group {
    key: Key,
    refs: u32,
    /// The one whose state it has, while it is tracked.
    tracked: Option<u32>,
    output: u32,
    input: u32,
}

#[derive(Default)]
struct Defaults {
    /// The global that has them, and whether it can be written to.
    metadata: Option<(u32, bool)>,
    sink: String,
    source: String,
    configured_sink: String,
    configured_source: String,
}

#[derive(Clone, Copy)]
enum ConfiguredDefault {
    Sink,
    Source,
}

/// What is known by the numbers of the server, for as long as the connection lasts.
struct Server {
    connection: Connection,
    failed: bool,
    seq: u32,
    /// The latest one that was received and sent back.
    generation: (i64, i64),
    proxies: BTreeMap<u32, Proxy>,
    syncs: HashMap<u32, Sync>,
    registry: u32,
    nodes: BTreeMap<u32, Node>,
    devices: BTreeMap<u32, Device>,
    links: BTreeMap<u32, Link>,
    groups: Vec<Group>,
    /// Their proxies.
    metadata: BTreeMap<u32, u32>,
    /// What it shares with this client.
    memory: HashMap<u32, OwnedFd>,
    defaults: Defaults,
}

impl Server {
    fn node_key(&self, id: u32) -> Option<Key> {
        self.nodes.get(&id).map(|node| node.key)
    }

    fn send(&mut self, object: u32, opcode: u32, body: Vec<Pod>) {
        let mut pods = vec![Pod::Struct(body)];
        if self.generation.0 != self.generation.1 {
            self.generation.1 = self.generation.0;
            // Says which globals this client knew of.
            pods.push(Pod::Struct(vec![Pod::Id(0), Pod::Struct(vec![Pod::Long(self.generation.0)])]));
        }
        self.seq = (self.seq + 1) & 0x3fff_ffff;
        // The thread that reads finds out as well, and connects again.
        self.failed |= send(&self.connection, object, opcode, self.seq, &pods).is_err();
    }

    fn sync(&mut self, sync: Sync) {
        let seq = (self.seq + 1) & 0x3fff_ffff;
        self.syncs.insert(seq, sync);
        self.send(CORE, method::SYNC, vec![uint(CORE), uint(seq)]);
    }

    /// The server only takes ids that leave no gap.
    fn new_proxy(&mut self, proxy: Proxy) -> u32 {
        let id = (0..).find(|id| !self.proxies.contains_key(id)).unwrap_or_default();
        self.proxies.insert(id, proxy);
        id
    }

    fn bind(&mut self, global: u32, interface: &str, proxy: Proxy) -> u32 {
        let id = self.new_proxy(proxy);
        let interface = string(&format!("PipeWire:Interface:{interface}"));
        self.send(self.registry, method::BIND, vec![uint(global), interface, Pod::Int(VERSION), uint(id)]);
        id
    }

    /// Its id is free once the server says so.
    fn destroy(&mut self, id: u32) {
        if let Some(proxy) = self.proxies.get_mut(&id) {
            *proxy = Proxy::Other;
            self.send(CORE, method::DESTROY, vec![uint(id)]);
        }
    }

    fn enum_params(&mut self, proxy: u32, param: u32) {
        let body = vec![Pod::Int(0), Pod::Id(param), Pod::Int(0), uint(ANY), Pod::None];
        self.send(proxy, method::ENUM_PARAMS, body);
    }

    fn set_param(&mut self, proxy: u32, param: u32, value: Pod) {
        self.send(proxy, method::SET_PARAM, vec![Pod::Id(param), Pod::Int(0), value]);
    }

    /// The device that sets the volumes of a node, and which of its routes.
    fn volume_device(&self, node: &Node) -> Option<(u32, i32)> {
        let (id, route) = (node.device?, node.route_device?);
        (!node.pro_audio && self.devices.get(&id)?.route_indexes.contains_key(&route)).then_some((id, route))
    }

    /// False if there is no such route.
    fn set_route(&mut self, logger: &Logger, device: u32, route: i32, props: Pod) -> bool {
        let found = self.devices.get(&device).and_then(|state| Some((state.proxy?, *state.route_indexes.get(&route)?)));
        let Some((proxy, index)) = found else {
            log!(logger, DEVICE, Critical, "Tried to change props of device {device} with untracked route {route}");
            return false;
        };
        let properties = [
            (ROUTE_DEVICE, Pod::Int(route)),
            (ROUTE_INDEX, Pod::Int(index)),
            (ROUTE_PROPS, props),
            (ROUTE_SAVE, Pod::Bool(true)),
        ];
        self.set_param(proxy, PARAM_ROUTE, object(ROUTE, PARAM_ROUTE, properties));
        true
    }
}

struct Service {
    env: Env,
    logger: Logger,
    tasks: Tasks<Self>,
    _following: Option<Following>,
    /// The name of this one.
    program: String,
    events: EventSender<PwEvent>,
    server: Option<Server>,
    was_connected: bool,
    nodes: Model<PwNode>,
    links: Model<PwLink>,
    groups: Model<PwLinkGroup>,
    status: PwStatus,
    known: (Model<PwNode>, Model<PwLink>, Model<PwLinkGroup>, PwStatus),
    /// Whether links and groups may have other ends or states than they are said to have.
    relinked: bool,
    listeners: BTreeMap<u64, Listener>,
}

/// The connection.
impl Service {
    fn opened(&mut self, connection: Connection) {
        log!(self.logger, CONNECTION, Info, "Connection established");
        let mut server = Server {
            connection,
            failed: false,
            seq: 0,
            generation: (0, 0),
            proxies: BTreeMap::from([(CORE, Proxy::Other), (CLIENT, Proxy::Other)]),
            syncs: HashMap::new(),
            registry: 0,
            nodes: BTreeMap::new(),
            devices: BTreeMap::new(),
            links: BTreeMap::new(),
            groups: Vec::new(),
            metadata: BTreeMap::new(),
            memory: HashMap::new(),
            defaults: Defaults::default(),
        };
        self.was_connected = true;
        server.send(CORE, method::HELLO, vec![Pod::Int(CORE_VERSION)]);
        let properties = [
            ("application.name", self.program.clone()),
            ("application.process.binary", self.program.clone()),
            ("application.process.id", std::process::id().to_string()),
        ];
        server.send(CLIENT, method::UPDATE_CLIENT_PROPERTIES, vec![dict(properties)]);
        server.registry = server.new_proxy(Proxy::Registry);
        server.send(CORE, method::GET_REGISTRY, vec![Pod::Int(VERSION), uint(server.registry)]);
        server.sync(Sync::Globals);
        self.server = Some(server);
    }

    fn closed(&mut self, error: &io::Error, was_open: bool) {
        if was_open {
            log!(self.logger, LOOP, Warning, "Pipewire connection lost: {error}");
        } else if self.was_connected {
            log!(self.logger, LOOP, Info, "Failed to connect to pipewire: {error}");
        } else {
            log!(self.logger, LOOP, Critical, "Failed to connect to pipewire: {error}");
            // It is only said once.
            self.was_connected = true;
        }
        self.reset();
    }

    fn reset(&mut self) {
        for id in self.listeners.keys().copied().collect::<Vec<_>>() {
            self.stop_peaks(id);
        }
        self.server = None;
        self.nodes.clear();
        self.links.clear();
        self.groups.clear();
        self.status = PwStatus::default();
    }

    fn received(&mut self, message: Message) {
        let Some(server) = &mut self.server else { return };
        if let Some(footer) = &message.footer {
            let mut fields = footer.fields();
            while let (Some(kind), Some(value)) = (fields.id(), fields.pod()) {
                if let (0, Some(generation)) = (kind, value.fields().long()) {
                    server.generation.0 = server.generation.0.max(generation);
                }
            }
        }
        let mut fields = message.body.fields();
        let known = if message.object == CORE {
            self.core_event(message.opcode, &mut fields, message.fds)
        } else {
            match (server.proxies.get(&message.object).copied(), message.opcode) {
                (Some(Proxy::Registry), 0) => self.global(&mut fields),
                (Some(Proxy::Registry), 1) => fields.uint().map(|id| self.global_removed(id)),
                (Some(Proxy::Node(id)), 0) => self.node_info(id, &mut fields),
                (Some(Proxy::Node(id)), 1) => self.node_param(id, &mut fields),
                (Some(Proxy::Device(id)), 0) => self.device_info(id, &mut fields),
                (Some(Proxy::Device(id)), 1) => self.device_param(id, &mut fields),
                (Some(Proxy::Link(id)), 0) => self.link_info(id, &mut fields),
                (Some(Proxy::Metadata(id)), 0) => self.metadata_property(id, &mut fields),
                (Some(Proxy::Peaks(id)), opcode) => self.peaks_event(id, opcode, &mut fields, &message.fds),
                _ => Some(()),
            }
        };
        if known.is_none() {
            log!(self.logger, LOOP, Warning, "Invalid event {} of object {}", message.opcode, message.object);
        }
    }

    fn core_event(&mut self, opcode: u32, fields: &mut Fields<'_>, fds: Vec<OwnedFd>) -> Option<()> {
        let server = self.server.as_mut()?;
        match opcode {
            // Done
            1 => {
                let (id, seq) = (fields.uint()?, fields.uint()?);
                if let Some(sync) = server.syncs.remove(&seq).filter(|_| id == CORE) {
                    self.synced(sync);
                }
            }
            // Ping
            2 => {
                let (id, seq) = (fields.uint()?, fields.uint()?);
                server.send(CORE, method::PONG, vec![uint(id), uint(seq)]);
            }
            // Error
            3 => {
                let (id, _seq, code) = (fields.uint()?, fields.int()?, fields.int()?);
                let text = fields.string()?.unwrap_or_default();
                // They come from things that went while they were asked for.
                if code == -libc::ENOENT || code == -libc::ESTALE {
                    log!(self.logger, LOOP, Debug, "Ignoring non-fatal error on object {id} with code {code} {text}");
                    return Some(());
                }
                if let Some(Proxy::Peaks(monitor)) = server.proxies.get(&id).copied() {
                    log!(self.logger, PEAK, Warning, "Peak monitor stream error: {text}");
                    self.stop_peaks(monitor);
                    return Some(());
                }
                log!(self.logger, LOOP, Warning, "Pipewire error on object {id} with code {code} {text}");
                self.reset();
            }
            // RemoveId
            4 => {
                let id = fields.uint()?;
                match server.proxies.remove(&id) {
                    Some(Proxy::Node(id)) => server.nodes.get_mut(&id)?.proxy = None,
                    Some(Proxy::Device(id)) => server.devices.get_mut(&id)?.proxy = None,
                    Some(Proxy::Link(id)) => server.links.get_mut(&id)?.proxy = None,
                    Some(Proxy::Peaks(monitor)) => self.stop_peaks(monitor),
                    _ => {}
                }
            }
            // AddMem
            6 => {
                let (id, _kind, fd) = (fields.uint()?, fields.id()?, fields.fd()?);
                server.memory.insert(id, fds.into_iter().nth(fd)?);
            }
            // RemoveMem
            7 => _ = server.memory.remove(&fields.uint()?),
            _ => {}
        }
        Some(())
    }

    fn synced(&mut self, sync: Sync) {
        let Some(server) = &mut self.server else { return };
        match sync {
            Sync::Globals => server.sync(Sync::Bindings),
            Sync::Bindings => {
                log!(self.logger, REGISTRY, Info, "Initial state sync complete.");
                self.status.ready = true;
            }
            Sync::Node(id) => {
                if let Some(node) = server.nodes.get_mut(&id).filter(|node| node.syncing) {
                    node.syncing = false;
                    if let Some(node) = self.nodes.get_mut(node.key) {
                        node.ready = true;
                    }
                }
            }
            Sync::Device(id) => {
                if let Some(device) = server.devices.get_mut(&id).filter(|device| !device.staging.is_empty()) {
                    device.route_indexes.retain(|route, _| device.staging.contains(route));
                }
            }
        }
    }

    /// Gives links and groups the ends and states they have now.
    fn relink(&mut self) {
        let Some(server) = &self.server else { return };
        for link in server.links.values() {
            let ends = (server.node_key(link.output), server.node_key(link.input));
            if self.links.get(link.key).is_some_and(|known| (known.source, known.target) != ends)
                && let Some(known) = self.links.get_mut(link.key)
            {
                (known.source, known.target) = ends;
            }
        }
        for group in &server.groups {
            let tracked = group.tracked.and_then(|id| self.links.get(server.links.get(&id)?.key));
            let state = tracked.map_or(PwLinkState::Unlinked, |link| link.state);
            let (source, target) = (server.node_key(group.output), server.node_key(group.input));
            let now = PwLinkGroup { source, target, state };
            if self.groups.get(group.key).is_some_and(|known| *known != now)
                && let Some(known) = self.groups.get_mut(group.key)
            {
                *known = now;
            }
        }
    }

    fn settle(&mut self) {
        if self.server.as_ref().is_some_and(|server| server.failed) {
            self.reset();
        }
        if std::mem::take(&mut self.relinked) {
            self.relink();
        }
        // Most messages, like those of peaks, change nothing here.
        let is_touched = self.nodes.is_touched() || self.links.is_touched() || self.groups.is_touched();
        if !is_touched && self.status == self.known.3 {
            return;
        }

        let nodes = self.known.0.update(&mut self.nodes);
        let links = self.known.1.update(&mut self.links);
        let groups = self.known.2.update(&mut self.groups);
        let status = self.known.3.changes_to(&self.status);
        self.known.3 = self.status.clone();
        let events = &self.events;
        let node = |event| _ = events.send(PwEvent::Node(event));
        let link = |event| _ = events.send(PwEvent::Link(event));
        let group = |event| _ = events.send(PwEvent::LinkGroup(event));
        nodes.added.into_iter().for_each(node);
        links.added.into_iter().for_each(link);
        groups.added.into_iter().for_each(group);
        nodes.changed.into_iter().for_each(node);
        links.changed.into_iter().for_each(link);
        groups.changed.into_iter().for_each(group);
        status.into_iter().for_each(|change| _ = events.send(PwEvent::Changed(change)));
        groups.removed.into_iter().for_each(group);
        links.removed.into_iter().for_each(link);
        nodes.removed.into_iter().for_each(node);
    }
}

/// What exists.
impl Service {
    fn global(&mut self, fields: &mut Fields<'_>) -> Option<()> {
        let (id, permissions) = (fields.uint()?, fields.uint()?);
        let interface = fields.string()??;
        let _version = fields.int()?;
        let properties = fields.dict()?;
        let property = |name: &str| properties.iter().find(|(key, _)| *key == name).map(|(_, value)| *value);
        let text = |name| property(name).unwrap_or_default().to_owned();
        let server = self.server.as_mut()?;
        match interface.strip_prefix("PipeWire:Interface:").unwrap_or_default() {
            "Node" => {
                let device = property("device.id").and_then(|device| {
                    let known = device.parse().ok().filter(|device| server.devices.contains_key(device));
                    if known.is_none() {
                        log!(self.logger, NODE, Critical, "The device {device:?} of node {id} doesn't exist.");
                    }
                    known
                });
                let node = PwNode {
                    id,
                    name: text("node.name"),
                    description: text("node.description"),
                    nickname: text("node.nick"),
                    node_type: PwNodeType::of_media_class(property("media.class").unwrap_or_default()),
                    is_monitor: matches!(property("media.category"), Some("Monitor" | "Manager")),
                    ..Default::default()
                };
                log!(self.logger, REGISTRY, Debug, "New node {id} {}", node.name);
                let key = self.nodes.push(node);
                let node = Node {
                    key,
                    serial: property("object.serial").and_then(|serial| serial.parse().ok()),
                    refs: 0,
                    proxy: None,
                    device,
                    syncing: false,
                    pro_audio: false,
                    route_device: None,
                    volume_step: None,
                    server_volumes: Vec::new(),
                    device_volumes: Vec::new(),
                    waiting_volumes: Vec::new(),
                };
                server.nodes.insert(id, node);
                self.relinked = true;
                self.find_defaults();
            }
            "Device" => _ = server.devices.insert(id, Device::default()),
            "Link" => {
                let node = |name| property(name).and_then(|id| id.parse().ok()).unwrap_or(ANY);
                let (output, input) = (node("link.output.node"), node("link.input.node"));
                let (source, target) = (server.node_key(output), server.node_key(input));
                let key = self.links.push(PwLink { id, source, target, ..Default::default() });
                server.links.insert(id, Link { key, refs: 0, proxy: None, output, input });
                self.add_to_group(id);
            }
            "Metadata" if property("metadata.name") == Some("default") => {
                // Both writing and calling its methods.
                let writable = permissions & 0o300 == 0o300;
                let proxy = server.bind(id, "Metadata", Proxy::Metadata(id));
                server.metadata.insert(id, proxy);
                server.defaults.metadata = Some((id, writable));
            }
            _ => {}
        }
        Some(())
    }

    fn global_removed(&mut self, id: u32) {
        self.stop_peaks_of(id);
        let Some(server) = &mut self.server else { return };
        if let Some(proxy) = server.metadata.remove(&id) {
            server.destroy(proxy);
            server.defaults.metadata.take_if(|(metadata, _)| *metadata == id);
        } else if let Some(link) = server.links.remove(&id) {
            link.proxy.into_iter().for_each(|proxy| server.destroy(proxy));
            self.links.remove(link.key);
            self.remove_from_group(id, (link.output, link.input));
        } else if let Some(node) = server.nodes.remove(&id) {
            node.proxy.into_iter().for_each(|proxy| server.destroy(proxy));
            if let Some(device) = node.device.filter(|_| node.refs > 0) {
                self.unref_device(device);
            }
            self.nodes.remove(node.key);
            self.relinked = true;
            for default in [
                &mut self.status.default_audio_sink,
                &mut self.status.default_audio_source,
                &mut self.status.default_configured_audio_sink,
                &mut self.status.default_configured_audio_source,
            ] {
                default.take_if(|key| *key == node.key);
            }
            // One with the same name may be there already.
            self.find_defaults();
        } else if let Some(device) = server.devices.remove(&id) {
            device.proxy.into_iter().for_each(|proxy| server.destroy(proxy));
            for node in server.nodes.values_mut() {
                node.device.take_if(|device| *device == id);
            }
        }
    }

    fn with_node(&mut self, key: Key, act: impl FnOnce(&mut Self, u32)) {
        if let Some(id) = self.nodes.get(key).map(|node| node.id) {
            act(self, id);
        }
    }

    fn with_link(&mut self, key: Key, act: impl FnOnce(&mut Self, u32)) {
        if let Some(id) = self.links.get(key).map(|link| link.id) {
            act(self, id);
        }
    }
}

/// Nodes and the devices behind them.
impl Service {
    fn ref_node(&mut self, id: u32) {
        let Some(server) = &mut self.server else { return };
        let Some(node) = server.nodes.get_mut(&id) else { return };
        node.refs += 1;
        if node.refs > 1 {
            return;
        }
        // The routes of the device are needed before the first volumes of the node.
        if let Some(device) =
            node.device.and_then(|device| server.devices.get_mut(&device).map(|state| (device, state)))
        {
            let (id, state) = device;
            state.refs += 1;
            if state.refs == 1 {
                let proxy = server.bind(id, "Device", Proxy::Device(id));
                server.devices.entry(id).and_modify(|device| device.proxy = Some(proxy));
            }
        }
        let proxy = server.bind(id, "Node", Proxy::Node(id));
        server.nodes.entry(id).and_modify(|node| node.proxy = Some(proxy));
    }

    fn unref_node(&mut self, id: u32) {
        let Some(server) = &mut self.server else { return };
        let Some(node) = server.nodes.get_mut(&id).filter(|node| node.refs > 0) else { return };
        node.refs -= 1;
        if node.refs > 0 {
            return;
        }
        let proxy = node.proxy.take();
        node.syncing = false;
        node.route_device = None;
        node.server_volumes.clear();
        node.device_volumes.clear();
        node.waiting_volumes.clear();
        let (key, device) = (node.key, node.device);
        proxy.into_iter().for_each(|proxy| server.destroy(proxy));
        if let Some(node) = self.nodes.get_mut(key) {
            node.ready = false;
            node.properties.clear();
            node.channels.clear();
            node.volumes.clear();
        }
        device.into_iter().for_each(|device| self.unref_device(device));
    }

    fn unref_device(&mut self, id: u32) {
        let Some(server) = &mut self.server else { return };
        let Some(device) = server.devices.get_mut(&id).filter(|device| device.refs > 0) else { return };
        device.refs -= 1;
        if device.refs == 0 {
            // The volumes stay known, for when it is tracked again.
            let route_volumes = std::mem::take(&mut device.route_volumes);
            let device = std::mem::replace(device, Device { route_volumes, ..Default::default() });
            device.proxy.into_iter().for_each(|proxy| server.destroy(proxy));
        }
    }

    fn node_info(&mut self, id: u32, fields: &mut Fields<'_>) -> Option<()> {
        let (_id, _inputs, _outputs) = (fields.uint()?, fields.uint()?, fields.uint()?);
        let changed = fields.long()?;
        let (_inputs, _outputs, _state, _error) = (fields.uint()?, fields.uint()?, fields.id()?, fields.string()?);
        let (properties, parameters) = (fields.dict()?, fields.parameters()?);
        let server = self.server.as_mut()?;
        let node = server.nodes.get_mut(&id)?;
        let key = node.key;
        let proxy = node.proxy?;

        if changed & 1 << 3 != 0 {
            let get = |name: &str| properties.iter().find(|(key, _)| *key == name).map(|(_, value)| *value);
            node.pro_audio = matches!(get("device.profile.pro"), Some("true" | "1"));
            let mut volumes = None;
            if let (Some(device), Some(route)) = (node.device, get("card.profile.device")) {
                node.route_device = route.parse().ok();
                if node.route_device.is_none() {
                    log!(self.logger, NODE, Critical, "The card.profile.device {route:?} of node {id} is no number.");
                }
                let route = node.route_device;
                volumes = route.and_then(|route| server.devices.get(&device)?.route_volumes.get(&route)).cloned();
            }
            if let Some(node) = self.nodes.get_mut(key) {
                node.properties = properties.iter().map(|(key, value)| ((*key).into(), (*value).into())).collect();
            }
            volumes.iter().for_each(|volumes| self.update_volumes(id, volumes));
        }

        let is_audio = self.nodes.get(key).is_some_and(PwNode::is_audio);
        let server = self.server.as_mut()?;
        if changed & 1 << 4 != 0 && is_audio {
            for (_, flags) in parameters.iter().filter(|(param, _)| *param == PARAM_PROPS) {
                if flags & READ_WRITE == READ_WRITE {
                    server.enum_params(proxy, PARAM_PROPS);
                } else {
                    log!(self.logger, NODE, Warning, "The volumes of node {id} can't be both read and written.");
                }
            }
        }
        let ready = self.nodes.get(key).is_some_and(|node| node.ready);
        let node = server.nodes.get_mut(&id)?;
        if !ready && !node.syncing {
            node.syncing = true;
            server.sync(Sync::Node(id));
        }
        Some(())
    }

    fn node_param(&mut self, id: u32, fields: &mut Fields<'_>) -> Option<()> {
        let (_seq, param, index, _next) = (fields.int()?, fields.id()?, fields.uint()?, fields.uint()?);
        let value = fields.pod()?;
        let server = self.server.as_ref()?;
        let node = server.nodes.get(&id)?;
        // The device says what the volumes of its nodes are.
        if param == PARAM_PROPS && index == 0 && server.volume_device(node).is_none() {
            self.update_volumes(id, &Volumes::parse(value));
        }
        Some(())
    }

    fn update_volumes(&mut self, id: u32, new: &Volumes) {
        let Some(state) = self.server.as_mut().and_then(|server| server.nodes.get_mut(&id)) else { return };
        let Some(node) = self.nodes.get_mut(state.key).filter(|node| node.is_audio()) else { return };
        if new.volumes.len() != new.channels.len() {
            let (volumes, channels) = (new.volumes.len(), new.channels.len());
            log!(self.logger, NODE, Warning, "Node {id} has {volumes} volumes for {channels} channels.");
            return;
        }
        state.volume_step = new.step;
        state.server_volumes.clone_from(&new.volumes);
        node.channels.clone_from(&new.channels);
        node.volumes.clone_from(&new.volumes);
        node.muted = new.mute;
    }

    fn device_info(&mut self, id: u32, fields: &mut Fields<'_>) -> Option<()> {
        let (_id, changed) = (fields.uint()?, fields.long()?);
        let (_properties, parameters) = (fields.dict()?, fields.parameters()?);
        let server = self.server.as_mut()?;
        let device = server.devices.get_mut(&id)?;
        let route = parameters.iter().find(|(param, _)| *param == PARAM_ROUTE).filter(|_| changed & 1 << 1 != 0);
        if let Some((_, flags)) = route {
            if flags & READ_WRITE == READ_WRITE {
                device.staging.clear();
                device.responded = false;
                let proxy = device.proxy?;
                server.enum_params(proxy, PARAM_ROUTE);
                server.sync(Sync::Device(id));
            } else {
                log!(self.logger, DEVICE, Warning, "The routes of device {id} can't be both read and written.");
            }
        }
        Some(())
    }

    fn device_param(&mut self, id: u32, fields: &mut Fields<'_>) -> Option<()> {
        let (_seq, param, _index, _next) = (fields.int()?, fields.id()?, fields.uint()?, fields.uint()?);
        let value = fields.pod()?;
        if param != PARAM_ROUTE {
            return Some(());
        }
        let device = self.server.as_mut()?.devices.get_mut(&id)?;
        if !std::mem::replace(&mut device.responded, true) && std::mem::take(&mut device.waiting) {
            self.device_ready(id);
        }

        let route = value.object()?;
        let number = |key| route.get(key).and_then(Pod::int);
        let (route_device, index) = (number(ROUTE_DEVICE)?, number(ROUTE_INDEX)?);
        let volumes = Volumes::parse(route.get(ROUTE_PROPS).unwrap_or(&Pod::None));
        let server = self.server.as_mut()?;
        let device = server.devices.get_mut(&id)?;
        device.staging.push(route_device);
        device.route_indexes.insert(route_device, index);
        device.route_volumes.insert(route_device, volumes.clone());
        for node in self.nodes_on(id) {
            let server = self.server.as_ref()?;
            if server.volume_device(server.nodes.get(&node)?) == Some((id, route_device)) {
                self.update_volumes(node, &volumes);
            }
        }
        Some(())
    }

    fn nodes_on(&self, device: u32) -> Vec<u32> {
        let nodes = self.server.iter().flat_map(|server| &server.nodes);
        nodes.filter(|(_, node)| node.device == Some(device)).map(|(id, _)| *id).collect()
    }

    /// It has answered to the last volumes, and gets those that were set meanwhile.
    fn device_ready(&mut self, id: u32) {
        for node in self.nodes_on(id) {
            let Some(server) = &mut self.server else { return };
            let Some(node) = server.nodes.get_mut(&node) else { continue };
            let volumes = std::mem::take(&mut node.waiting_volumes);
            if volumes.is_empty() || volumes == node.device_volumes {
                continue;
            }
            node.device_volumes.clone_from(&volumes);
            if let Some(node) = self.nodes.get_mut(node.key) {
                node.volumes.clone_from(&volumes);
            }
            if let Some(route) = node.route_device {
                server.set_route(&self.logger, id, route, volumes_pod(&volumes));
            }
        }
    }

    fn set_muted(&mut self, id: u32, muted: bool) {
        let Some(server) = &mut self.server else { return };
        let Some(node) = server.nodes.get(&id) else { return };
        let Some(state) = self.nodes.get_mut(node.key).filter(|node| node.is_audio()) else { return };
        let Some(proxy) = node.proxy else {
            log!(self.logger, NODE, Critical, "Tried to change mute state for node {id} which is not bound.");
            return;
        };
        if state.muted == muted {
            return;
        }
        if let Some((device, route)) = server.volume_device(node) {
            if !server.set_route(&self.logger, device, route, mute_pod(muted)) {
                return;
            }
        } else {
            server.set_param(proxy, PARAM_PROPS, mute_pod(muted));
        }
        state.muted = muted;
    }

    fn set_volumes(&mut self, id: u32, volumes: &[f32]) {
        let Some(server) = &mut self.server else { return };
        let Some(node) = server.nodes.get(&id) else { return };
        let Some(state) = self.nodes.get_mut(node.key).filter(|node| node.is_audio()) else { return };
        let Some(proxy) = node.proxy else {
            log!(self.logger, NODE, Critical, "Tried to change node volumes for node {id} which is not bound.");
            return;
        };
        let volumes: Vec<f32> = volumes.iter().map(|volume| volume.max(0.0)).collect();
        if volumes == state.volumes {
            return;
        }
        if volumes.len() != state.volumes.len() {
            let (new, old) = (volumes.len(), state.volumes.len());
            log!(self.logger, NODE, Critical, "Tried to set {new} volumes of node {id}, which has {old} channels.");
            return;
        }

        let Some((device, route)) = server.volume_device(node) else {
            server.set_param(proxy, PARAM_PROPS, volumes_pod(&volumes));
            state.volumes = volumes;
            return;
        };
        if server.devices.get(&device).is_some_and(|device| device.waiting) {
            log!(self.logger, NODE, Info, "Waiting to change volumes of node {id} to {volumes:?} via device");
            server.nodes.entry(id).and_modify(|node| node.waiting_volumes.clone_from(&volumes));
        } else {
            let step = node.volume_step.filter(|_| !node.server_volumes.is_empty());
            let changes = |(new, old): (&f32, &f32)| *new == 0.0 || step.is_none_or(|step| (new - old).abs() >= step);
            // One that is too small isn't answered by the device, which would be waited for forever.
            if step.is_none() || volumes.iter().zip(&node.server_volumes).any(changes) {
                log!(self.logger, NODE, Info, "Changing volumes of node {id} to {volumes:?} via device");
                if !server.set_route(&self.logger, device, route, volumes_pod(&volumes)) {
                    return;
                }
                server.nodes.entry(id).and_modify(|node| node.device_volumes.clone_from(&volumes));
                server.devices.entry(device).and_modify(|device| device.waiting = true);
            } else {
                log!(self.logger, NODE, Info, "Ignoring volume change of node {id} as it is too small.");
            }
        }
        state.volumes = volumes;
    }
}

/// Links and groups of them.
impl Service {
    fn ref_link(&mut self, id: u32) {
        let Some(server) = &mut self.server else { return };
        let Some(link) = server.links.get_mut(&id) else { return };
        link.refs += 1;
        if link.refs == 1 {
            let proxy = server.bind(id, "Link", Proxy::Link(id));
            server.links.entry(id).and_modify(|link| link.proxy = Some(proxy));
        }
    }

    fn unref_link(&mut self, id: u32) {
        let Some(server) = &mut self.server else { return };
        let Some(link) = server.links.get_mut(&id).filter(|link| link.refs > 0) else { return };
        link.refs -= 1;
        if link.refs == 0 {
            let (key, proxy) = (link.key, link.proxy.take());
            proxy.into_iter().for_each(|proxy| server.destroy(proxy));
            if let Some(link) = self.links.get_mut(key) {
                link.state = PwLinkState::Unlinked;
            }
            self.relinked = true;
        }
    }

    fn link_info(&mut self, id: u32, fields: &mut Fields<'_>) -> Option<()> {
        let _id = fields.uint()?;
        let (output, _port, input, _input_port) = (fields.uint()?, fields.uint()?, fields.uint()?, fields.uint()?);
        let (changed, state) = (fields.long()?, fields.int()?);
        let link = self.server.as_mut()?.links.get_mut(&id)?;
        let old = (link.output, link.input);
        let is_new = old != (output, input);
        (link.output, link.input) = (output, input);
        self.relinked = true;
        if changed & 1 != 0 {
            let state = PwLinkState::from_number(state.into());
            self.links.get_mut(link.key)?.state = state.unwrap_or(PwLinkState::Error);
        }
        if is_new {
            log!(self.logger, LINK, Warning, "Got unexpected nodes for link {id}: {output} -> {input}");
            self.remove_from_group(id, old);
            self.add_to_group(id);
        }
        Some(())
    }

    fn add_to_group(&mut self, id: u32) {
        let Some(server) = &mut self.server else { return };
        let Some(Link { output, input, .. }) = server.links.get(&id) else { return };
        let (output, input) = (*output, *input);
        if output != ANY
            && input != ANY
            && !server.groups.iter().any(|group| (group.output, group.input) == (output, input))
        {
            let (source, target) = (server.node_key(output), server.node_key(input));
            let key = self.groups.push(PwLinkGroup { source, target, ..Default::default() });
            server.groups.push(Group { key, refs: 0, tracked: None, output, input });
        }
    }

    /// After the link is gone or connects others than these.
    fn remove_from_group(&mut self, id: u32, ends: (u32, u32)) {
        let Some(server) = &mut self.server else { return };
        // The groups of others have lost nothing.
        let is_empty = !server.links.values().any(|link| (link.output, link.input) == ends);
        let is_gone = |group: &mut Group| is_empty && (group.output, group.input) == ends;
        let empty = server.groups.extract_if(.., is_gone).collect::<Vec<_>>();
        let lost: Vec<_> =
            server.groups.iter_mut().filter(|group| group.tracked == Some(id)).map(|group| group.key).collect();
        for group in empty {
            self.groups.remove(group.key);
            if group.tracked == Some(id) {
                self.unref_link(id);
            }
        }
        for key in lost {
            self.unref_link(id);
            self.follow_link(key);
        }
    }

    /// Takes the state of a group from its first link.
    fn follow_link(&mut self, key: Key) {
        let Some(server) = &mut self.server else { return };
        let Some(group) = server.groups.iter_mut().find(|group| group.key == key) else { return };
        let mut links = server.links.iter();
        let link = links.find(|(_, link)| (link.output, link.input) == (group.output, group.input));
        group.tracked = link.map(|(id, _)| *id);
        self.relinked = true;
        group.tracked.into_iter().for_each(|link| self.ref_link(link));
    }

    fn track_group(&mut self, key: Key, track: bool) {
        let Some(server) = &mut self.server else { return };
        let Some(group) = server.groups.iter_mut().find(|group| group.key == key) else { return };
        if track {
            group.refs += 1;
            if group.refs == 1 {
                self.follow_link(key);
            }
        } else if group.refs > 0 {
            group.refs -= 1;
            if let Some(link) = group.tracked.take_if(|_| group.refs == 0) {
                self.relinked = true;
                self.unref_link(link);
            }
        }
    }
}

/// The default sink and source.
impl Service {
    fn metadata_property(&mut self, id: u32, fields: &mut Fields<'_>) -> Option<()> {
        let _subject = fields.uint()?;
        let (key, kind, value) = (fields.string()?, fields.string()?, fields.string()?);
        let defaults = &mut self.server.as_mut()?.defaults;
        if defaults.metadata.is_none_or(|(metadata, _)| metadata != id) {
            return Some(());
        }
        let (known, node) = match key {
            Some("default.audio.sink") => (&mut defaults.sink, &mut self.status.default_audio_sink),
            Some("default.audio.source") => (&mut defaults.source, &mut self.status.default_audio_source),
            Some("default.configured.audio.sink") => {
                (&mut defaults.configured_sink, &mut self.status.default_configured_audio_sink)
            }
            Some("default.configured.audio.source") => {
                (&mut defaults.configured_source, &mut self.status.default_configured_audio_source)
            }
            _ => return Some(()),
        };
        let mut name = String::new();
        if let (Some("Spa:String:JSON"), Some(value)) = (kind, value) {
            match json_strings(value).as_slice() {
                [key, value, ..] if key == "name" => name.clone_from(value),
                _ => log!(self.logger, DEFAULTS, Warning, "Failed to parse SPA default json: {value}"),
            }
        }
        *known = name;
        *node = None;
        self.find_defaults();
        Some(())
    }

    /// Looks for those that have a name but no node.
    fn find_defaults(&mut self) {
        let Some(Server { defaults, .. }) = &self.server else { return };
        for (node, name) in [
            (&mut self.status.default_audio_sink, &defaults.sink),
            (&mut self.status.default_audio_source, &defaults.source),
            (&mut self.status.default_configured_audio_sink, &defaults.configured_sink),
            (&mut self.status.default_configured_audio_source, &defaults.configured_source),
        ] {
            if node.is_none() && !name.is_empty() {
                *node = self.nodes.find(|node| node.name == *name);
            }
        }
    }

    fn set_configured(&mut self, which: ConfiguredDefault, node: Option<Key>) {
        let (flags, what, property) = match which {
            ConfiguredDefault::Sink => (PwNodeType::AUDIO_SINK, "sink", "default.configured.audio.sink"),
            ConfiguredDefault::Source => (PwNodeType::AUDIO_SOURCE, "source", "default.configured.audio.source"),
        };
        let name = match node {
            None => String::new(),
            Some(key) => {
                let Some(node) = self.nodes.get(key) else { return };
                if !node.node_type.contains(flags) {
                    log!(
                        self.logger,
                        DEFAULTS,
                        Critical,
                        "Cannot change default {what} to a node that is not a {what}."
                    );
                    return;
                }
                node.name.clone()
            }
        };
        let writable = self.server.as_mut().and_then(|server| Some((server.defaults.metadata?, server)));
        let Some(((id, writable), server)) = writable else {
            log!(self.logger, DEFAULTS, Critical, "Cannot set default node as metadata is not ready.");
            return;
        };
        let known = match which {
            ConfiguredDefault::Sink => &mut server.defaults.configured_sink,
            ConfiguredDefault::Source => &mut server.defaults.configured_source,
        };
        if *known == name {
            return;
        }
        if !writable {
            log!(self.logger, DEFAULTS, Critical, "Cannot set default node as write+execute permissions are missing.");
            return;
        }
        let value = if name.is_empty() { Pod::None } else { string(&serde_json::json!({"name": name}).to_string()) };
        *known = name;
        if let Some(proxy) = server.metadata.get(&id).copied() {
            let body = vec![uint(CORE), string(property), string("Spa:String:JSON"), value];
            server.send(proxy, method::SET_METADATA, body);
        }
    }
}
