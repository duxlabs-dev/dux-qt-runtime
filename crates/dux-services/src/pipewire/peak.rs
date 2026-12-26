//! Watching how loud a node is, with a node that listens to it.
//!
//! Ported from src/services/pipewire/peak.cpp of dux-qt-runtime (LGPL-3.0-only), without libpipewire's streams: the
//! node takes one port for each channel, as the session manager asks for, and reads the samples as they are.

use std::collections::BTreeMap;
use std::io;
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::graph::{Buffer, Follower, Graph, Mix, Target};
use super::pod::{CHOICE_ENUM, CHOICE_RANGE, Fields, Object, Pod, dict, object, string, uint};
use super::shm::Map;
use super::{ANY, CORE, PEAK, Proxy, PwAudioChannel, PwNodeType, Server, Service, method, realtime};
use crate::log;
use crate::model::Key;
use crate::service::{Waker, observed};
use crate::worker::Tasks;

/// Of PipeWire 1.0, whose nodes newer servers still know.
const CLIENT_NODE_VERSION: i32 = 5;

const UPDATE: u32 = 2;
const PORT_UPDATE: u32 = 3;
const SET_ACTIVE: u32 = 4;
/// What of a node or port is sent.
const PARAMS_AND_INFO: i32 = 3;

const INPUT: u32 = 0;

const FORMAT_OBJECT: u32 = 0x40003;
const BUFFERS_OBJECT: u32 = 0x40004;
const IO_OBJECT: u32 = 0x40006;
const PORT_CONFIG_OBJECT: u32 = 0x40008;

const ENUM_FORMAT: u32 = 3;
const FORMAT: u32 = 4;
const BUFFERS: u32 = 5;
const IO: u32 = 7;
const ENUM_PORT_CONFIG: u32 = 10;
const PORT_CONFIG: u32 = 11;

const SERIAL: i32 = 1;
const READ: i32 = 2;
const WRITE: i32 = 4;

const MEDIA_TYPE: u32 = 1;
const MEDIA_SUBTYPE: u32 = 2;
const AUDIO: u32 = 1;
const RAW: u32 = 1;
const DSP: u32 = 2;
const AUDIO_FORMAT: u32 = 0x10001;
const AUDIO_CHANNELS: u32 = 0x10004;
const AUDIO_POSITION: u32 = 0x10005;
const F32: u32 = if cfg!(target_endian = "little") { 0x11b } else { 0x11c };
const F32_PLANAR: u32 = 0x206;

const CONFIG_DIRECTION: u32 = 1;
const CONFIG_MODE: u32 = 2;
const CONFIG_FORMAT: u32 = 5;
const MODE_NONE: u32 = 0;
/// A port of plain samples for each channel.
const MODE_DSP: u32 = 3;

const NODE_REALTIME: i64 = 1;
const NODE_PORT_CONFIG: i64 = 1 << 3;
const NODE_NEEDS_CONFIG: i64 = 1 << 5;

const IO_BUFFERS: u32 = 1;
const MEMORY_POINTER: u32 = 1;
const MEMORY_ID: u32 = 4;
const COMMAND_START: u32 = 2;

const MAX_CHANNELS: usize = 64;

observed! {
    pub struct PwPeaks / PwPeaksChange {
        channels / Channels: Vec<PwAudioChannel> = Vec::new(),
        /// The highest of the last samples of each channel, on the scale of volumes.
        peaks / Peaks: Vec<f32> = Vec::new(),
        /// The highest of them all.
        peak / Peak: f32 = 0.0,
    }
}

// Levels are a snapshot. Never queue a history of audio samples behind
// a slow frame or block the PipeWire thread waiting for the UI.
type Latest = Arc<Mutex<Option<PwPeaks>>>;
pub(super) struct Publisher {
    latest: Latest,
    wake: Waker,
}
pub(super) fn channel(wake: Waker) -> (Publisher, Latest) {
    let latest = Latest::default();
    (Publisher { latest: latest.clone(), wake }, latest)
}

/// Watches a node until dropped.
pub struct PwPeakMonitor {
    tasks: Option<Tasks<Service>>,
    id: u64,
    events: Latest,
    shown: Mutex<PwPeaks>,
}

impl PwPeakMonitor {
    pub(super) fn new(tasks: Option<Tasks<Service>>, id: u64, events: Latest) -> Self {
        Self { tasks, id, events, shown: Mutex::default() }
    }

    pub fn drain(&self) -> impl Iterator<Item = PwPeaksChange> {
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        let latest = self.events.lock().unwrap_or_else(PoisonError::into_inner).take();
        let changes = latest
            .map(|new| {
                let changes = shown.changes_to(&new);
                *shown = new;
                changes
            })
            .unwrap_or_default();
        changes.into_iter()
    }
}

impl Drop for PwPeakMonitor {
    fn drop(&mut self) {
        let id = self.id;
        if let Some(tasks) = &self.tasks {
            tasks.run(move |state| state.stop_peaks(id));
        }
    }
}

/// The node that listens for one monitor.
pub(super) struct Listener {
    /// The global id of what it listens to.
    node: u32,
    proxy: u32,
    events: Publisher,
    state: PwPeaks,
    graph: Arc<Mutex<Graph>>,
    follower: Option<Follower>,
    config: Option<Pod>,
    /// The format of each port once it has one.
    ports: Vec<Option<Pod>>,
}

impl Listener {
    fn update(&mut self, state: PwPeaks) {
        if self.state == state {
            return;
        }
        self.state = state.clone();
        let first = self.events.latest.lock().unwrap_or_else(PoisonError::into_inner).replace(state).is_none();
        if first {
            (self.events.wake)();
        }
    }

    fn silence(&mut self) {
        let channels = self.state.channels.clone();
        self.update(PwPeaks { peaks: vec![0.0; channels.len()], channels, peak: 0.0 });
    }

    fn graph(&self) -> MutexGuard<'_, Graph> {
        self.graph.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn node_update(config: Option<&Pod>, properties: Pod) -> Vec<Pod> {
    let raw = [(MEDIA_TYPE, Pod::Id(AUDIO)), (MEDIA_SUBTYPE, Pod::Id(RAW)), (AUDIO_FORMAT, Pod::Id(F32))];
    let modes = Pod::Choice(CHOICE_ENUM, vec![Pod::Id(MODE_DSP), Pod::Id(MODE_DSP)]);
    let mut params = vec![
        object(FORMAT_OBJECT, ENUM_FORMAT, raw),
        object(PORT_CONFIG_OBJECT, ENUM_PORT_CONFIG, [(CONFIG_DIRECTION, Pod::Id(INPUT)), (CONFIG_MODE, modes)]),
    ];
    // The session manager gives up on a node that doesn't say how it is configured.
    let unconfigured = || {
        let properties = [(CONFIG_DIRECTION, Pod::Id(INPUT)), (CONFIG_MODE, Pod::Id(MODE_NONE))];
        object(PORT_CONFIG_OBJECT, PORT_CONFIG, properties)
    };
    params.push(config.cloned().unwrap_or_else(unconfigured));
    let (config_flags, node_flags) = match config {
        Some(_) => (SERIAL | READ | WRITE, NODE_REALTIME | NODE_PORT_CONFIG),
        None => (READ | WRITE, NODE_REALTIME | NODE_PORT_CONFIG | NODE_NEEDS_CONFIG),
    };
    let mut info = vec![
        Pod::Int(i32::try_from(MAX_CHANNELS).unwrap_or_default()),
        Pod::Int(0),
        // Its flags, properties and parameters.
        Pod::Long(7),
        Pod::Long(node_flags),
    ];
    if let Pod::Struct(properties) = properties {
        info.extend(properties);
    }
    info.push(Pod::Int(3));
    for (param, flags) in [(ENUM_FORMAT, READ), (ENUM_PORT_CONFIG, READ), (PORT_CONFIG, config_flags)] {
        info.extend([Pod::Id(param), Pod::Int(flags)]);
    }
    update(vec![Pod::Int(PARAMS_AND_INFO)], params, info)
}

fn port_update(port: u32, channel: PwAudioChannel, format: Option<&Pod>) -> Vec<Pod> {
    let samples = [(MEDIA_TYPE, Pod::Id(AUDIO)), (MEDIA_SUBTYPE, Pod::Id(DSP)), (AUDIO_FORMAT, Pod::Id(F32_PLANAR))];
    let range = |values: [i32; 3]| Pod::Choice(CHOICE_RANGE, values.map(Pod::Int).into());
    let mut params = vec![
        object(FORMAT_OBJECT, ENUM_FORMAT, samples),
        object(IO_OBJECT, IO, [(1, Pod::Id(IO_BUFFERS)), (2, Pod::Int(8))]),
    ];
    if let Some(format) = format {
        params.push(format.clone());
        // How many, of how many blocks, of how many bytes, and the bytes from one sample to the next.
        let buffers =
            [(1, range([1, 1, 32])), (2, Pod::Int(1)), (3, range([8192 * 4, 64, i32::MAX])), (4, Pod::Int(4))];
        params.push(object(BUFFERS_OBJECT, BUFFERS, buffers));
    }
    let name = channel.short_name();
    let properties = dict([
        ("format.dsp", "32 bit float mono audio"),
        ("port.name", &format!("input_{name}")),
        ("audio.channel", &name),
        ("port.ignore-latency", "true"),
    ]);
    // Its flags, rate, properties and parameters.
    let mut info = vec![Pod::Long(15), Pod::Long(0), Pod::Int(0), Pod::Int(1)];
    if let Pod::Struct(properties) = properties {
        info.extend(properties);
    }
    info.push(Pod::Int(4));
    let (format_flags, buffer_flags) = if format.is_some() { (READ | WRITE, READ) } else { (WRITE, 0) };
    for (param, flags) in [(ENUM_FORMAT, READ), (IO, READ), (FORMAT, format_flags), (BUFFERS, buffer_flags)] {
        info.extend([Pod::Id(param), Pod::Int(flags)]);
    }
    update(vec![uint(INPUT), uint(port), Pod::Int(PARAMS_AND_INFO)], params, info)
}

fn update(mut head: Vec<Pod>, params: Vec<Pod>, info: Vec<Pod>) -> Vec<Pod> {
    head.push(Pod::Int(i32::try_from(params.len()).unwrap_or_default()));
    head.extend(params);
    head.push(Pod::Struct(info));
    head
}

/// The channels that a port configuration asks for. None if this can't do as it says.
fn configured_channels(config: &Object) -> Option<Vec<PwAudioChannel>> {
    if config.get(CONFIG_DIRECTION)?.id()? != INPUT || config.get(CONFIG_MODE)?.id()? != MODE_DSP {
        return None;
    }
    let format = config.get(CONFIG_FORMAT)?.object()?;
    let count = usize::try_from(format.get(AUDIO_CHANNELS)?.int()?).ok().filter(|count| *count <= MAX_CHANNELS)?;
    let positions = format.get(AUDIO_POSITION).map_or(&[][..], Pod::array).iter().filter_map(Pod::id);
    Some(positions.map(PwAudioChannel).chain(std::iter::repeat(PwAudioChannel::Unknown)).take(count).collect())
}

impl Server {
    fn map(&self, memory: u32, offset: u32, size: u32) -> io::Result<Map> {
        Map::new(self.memory.get(&memory).ok_or(io::ErrorKind::NotFound)?, offset, size)
    }

    fn tell_error(&mut self, proxy: u32, code: i32, text: &str) {
        self.send(CORE, method::ERROR, vec![uint(proxy), Pod::Int(0), Pod::Int(-code), string(text)]);
    }
}

impl Service {
    pub(super) fn start_peaks(&mut self, id: u64, node: Key, events: Publisher) {
        let Some(server) = &mut self.server else { return };
        let Some(node) = self.nodes.get(node).filter(|node| node.is_audio()) else { return };
        let Some(state) = server.nodes.get(&node.id) else { return };
        let captures_sink = node.node_type.contains(PwNodeType::SINK).to_string();
        let target = state.serial.unwrap_or(node.id.into()).to_string();
        let node = node.id;
        let properties = dict([
            ("node.name", self.program.as_str()),
            ("media.class", "Stream/Input/Audio"),
            ("media.type", "Audio"),
            ("media.category", "Monitor"),
            ("media.name", "Peak detect"),
            ("application.name", "Quickshell Peak Detect"),
            ("stream.monitor", "true"),
            ("stream.is-live", "true"),
            ("stream.capture.sink", &captures_sink),
            ("target.object", &target),
            ("node.autoconnect", "true"),
            ("port.ignore-latency", "true"),
        ]);
        let proxy = server.new_proxy(Proxy::Peaks(id));
        let kind = string("PipeWire:Interface:ClientNode");
        let body = vec![string("client-node"), kind, Pod::Int(CLIENT_NODE_VERSION), properties.clone(), uint(proxy)];
        server.send(CORE, method::CREATE_OBJECT, body);
        server.send(proxy, UPDATE, node_update(None, properties));
        let listener = Listener {
            node,
            proxy,
            events,
            state: PwPeaks::default(),
            graph: Arc::default(),
            follower: None,
            config: None,
            ports: Vec::new(),
        };
        self.listeners.insert(id, listener);
        self.ref_node(node);
    }

    pub(super) fn stop_peaks(&mut self, id: u64) {
        let Some(mut listener) = self.listeners.remove(&id) else { return };
        listener.update(PwPeaks::default());
        if let Some(server) = &mut self.server {
            server.destroy(listener.proxy);
        }
        self.unref_node(listener.node);
    }

    /// When the node is gone.
    pub(super) fn stop_peaks_of(&mut self, node: u32) {
        let of_node = self.listeners.iter().filter(|(_, listener)| listener.node == node);
        for id in of_node.map(|(id, _)| *id).collect::<Vec<_>>() {
            self.stop_peaks(id);
        }
    }

    pub(super) fn peaks_event(&mut self, id: u64, opcode: u32, fields: &mut Fields<'_>, fds: &[OwnedFd]) -> Option<()> {
        let listener = self.listeners.get_mut(&id)?;
        let proxy = listener.proxy;
        let result = match opcode {
            0 => self.transport(id, fields, fds)?,
            1 => {
                let (param, _flags, value) = (fields.id()?, fields.int()?, fields.pod()?);
                if param == PORT_CONFIG { self.configure(id, value) } else { Ok(()) }
            }
            4 => {
                let command = fields.pod()?.object()?.id;
                let running = command == COMMAND_START;
                listener.graph().running = running;
                if !running {
                    listener.silence();
                }
                Ok(())
            }
            7 => {
                let (_direction, port) = (fields.uint()?, fields.uint()?);
                let (param, _flags, value) = (fields.id()?, fields.int()?, fields.pod()?);
                if param == FORMAT { self.set_port_format(id, port, value) } else { Ok(()) }
            }
            8 => self.use_buffers(id, fields)?,
            9 => {
                let (_direction, port, mix) = (fields.uint()?, fields.uint()? as usize, fields.uint()?);
                let (kind, memory) = (fields.id()?, fields.uint()?);
                let (offset, size) = (fields.uint()?, fields.uint()?);
                if kind != IO_BUFFERS {
                    return Some(());
                }
                let io = match memory {
                    ANY => Ok(None),
                    memory => self.server.as_ref()?.map(memory, offset, size).map(Some),
                };
                io.map(|io| {
                    if let Some(listener) = self.listeners.get(&id) {
                        mix_of(&mut listener.graph(), port, mix).io = io;
                    }
                })
            }
            10 => self.set_activation(id, fields, fds)?,
            11 => {
                let (_direction, port, mix, peer) =
                    (fields.uint()?, fields.uint()? as usize, fields.uint()?, fields.uint()?);
                if peer == ANY {
                    listener.graph().mixes.retain(|other| (other.port, other.id) != (port, mix));
                }
                Ok(())
            }
            // Clocks and positions, events, and ports that only the session manager adds.
            _ => Ok(()),
        };
        if let Err(error) = result {
            log!(self.logger, PEAK, Warning, "Peak monitor stream error: {error}");
            self.server.as_mut()?.tell_error(proxy, error.raw_os_error().unwrap_or(libc::EINVAL), &error.to_string());
        }
        Some(())
    }

    /// The memory it shares with the graph, and what wakes it.
    fn transport(&mut self, id: u64, fields: &mut Fields<'_>, fds: &[OwnedFd]) -> Option<io::Result<()>> {
        let (wake, _done) = (fds.get(fields.fd()?)?, fds.get(fields.fd()?)?);
        let (memory, offset, size) = (fields.uint()?, fields.uint()?, fields.uint()?);
        let server = self.server.as_mut()?;
        let listener = self.listeners.get_mut(&id)?;
        listener.follower = None;
        listener.graph().targets.clear();
        let start = || {
            let activation = server.map(memory, offset, size)?;
            let (env, logger, tasks) = (self.env.clone(), self.logger.clone(), self.tasks.clone());
            let peaks = move |levels: Vec<f32>| tasks.run(move |state| state.peaks(id, &levels));
            let started = move |thread| realtime::request(&env, &logger, thread);
            Follower::start(listener.graph.clone(), activation, wake.try_clone()?, started, peaks)
        };
        Some(start().map(|follower| {
            listener.follower = Some(follower);
            server.send(listener.proxy, SET_ACTIVE, vec![Pod::Bool(true)]);
        }))
    }

    fn configure(&mut self, id: u64, config: &Pod) -> io::Result<()> {
        let channels = config.object().and_then(configured_channels).ok_or(io::ErrorKind::Unsupported)?;
        let (Some(server), Some(listener)) = (&mut self.server, self.listeners.get_mut(&id)) else { return Ok(()) };
        for port in 0..listener.ports.len() {
            let port = uint(u32::try_from(port).unwrap_or_default());
            server.send(listener.proxy, PORT_UPDATE, vec![uint(INPUT), port, Pod::Int(0), Pod::Int(0), Pod::None]);
        }
        {
            let mut graph = listener.graph();
            graph.mixes.clear();
            graph.ports = channels.len();
        }
        listener.config = Some(config.clone());
        listener.ports = vec![None; channels.len()];
        let properties = dict::<&str, &str>([]);
        // The properties are those it was made with, so only the rest is sent.
        let mut update = node_update(listener.config.as_ref(), properties);
        if let Some(Pod::Struct(info)) = update.last_mut() {
            info[2] = Pod::Long(5);
        }
        server.send(listener.proxy, UPDATE, update);
        for (port, channel) in (0..).zip(&channels) {
            server.send(listener.proxy, PORT_UPDATE, port_update(port, *channel, None));
        }
        let peaks = vec![0.0; channels.len()];
        listener.update(PwPeaks { channels, peaks, peak: 0.0 });
        Ok(())
    }

    fn set_port_format(&mut self, id: u64, port: u32, format: &Pod) -> io::Result<()> {
        let (Some(server), Some(listener)) = (&mut self.server, self.listeners.get_mut(&id)) else { return Ok(()) };
        let index = port as usize;
        let (Some(slot), Some(channel)) = (listener.ports.get_mut(index), listener.state.channels.get(index)) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        *slot = match format {
            Pod::None => None,
            Pod::Object(new) => {
                if new.get(AUDIO_FORMAT).and_then(Pod::id) != Some(F32_PLANAR) {
                    return Err(io::ErrorKind::Unsupported.into());
                }
                Some(object(FORMAT_OBJECT, FORMAT, new.properties.iter().cloned()))
            }
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        let update = port_update(port, *channel, slot.as_ref());
        // The buffers were for the old one.
        for mix in listener.graph().mixes.iter_mut().filter(|mix| mix.port == index) {
            mix.buffers.clear();
        }
        server.send(listener.proxy, PORT_UPDATE, update);
        Ok(())
    }

    fn use_buffers(&mut self, id: u64, fields: &mut Fields<'_>) -> Option<io::Result<()>> {
        let (_direction, port, mix) = (fields.uint()?, fields.uint()? as usize, fields.uint()?);
        let (_flags, count) = (fields.uint()?, fields.uint()?);
        let server = self.server.as_ref()?;
        let mut buffers = Vec::new();
        for _ in 0..count.min(64) {
            let (memory, offset, size) = (fields.uint()?, fields.uint()?, fields.uint()?);
            let memory = match server.map(memory, offset, size) {
                Ok(memory) => Arc::new(memory),
                Err(error) => return Some(Err(error)),
            };
            // What is known about the buffer comes first, and then a chunk for each block of data.
            let mut chunk = 0_usize;
            for _ in 0..fields.uint()?.min(16) {
                let (_kind, size) = (fields.id()?, fields.uint()? as usize);
                chunk += size.next_multiple_of(8);
            }
            let mut first = None;
            for block in 0..fields.uint()?.min(64) {
                let (kind, place, _flags) = (fields.id()?, fields.uint()?, fields.uint()?);
                let (offset, size) = (fields.uint()?, fields.uint()?);
                if block == 0 {
                    first = Some((kind, place, offset, size));
                }
            }
            let (data, start, size) = match first? {
                (MEMORY_POINTER, place, _, size) => (memory.clone(), place as usize, size as usize),
                (MEMORY_ID, place, offset, size) => match server.map(place, offset, size) {
                    Ok(data) => (Arc::new(data), 0, size as usize),
                    Err(error) => return Some(Err(error)),
                },
                _ => return Some(Err(io::ErrorKind::Unsupported.into())),
            };
            buffers.push(Buffer { memory, chunk, data, start, size });
        }
        mix_of(&mut self.listeners.get(&id)?.graph(), port, mix).buffers = buffers;
        Some(Ok(()))
    }

    fn set_activation(&mut self, id: u64, fields: &mut Fields<'_>, fds: &[OwnedFd]) -> Option<io::Result<()>> {
        let (node, wake) = (fields.uint()?, fields.pod()?);
        let (memory, offset, size) = (fields.uint()?, fields.uint()?, fields.uint()?);
        let mut graph = self.listeners.get(&id)?.graph();
        graph.targets.retain(|target| target.node != node);
        if memory == ANY {
            return Some(Ok(()));
        }
        let Pod::Fd(wake) = wake else { return None };
        let wake = fds.get(usize::try_from(*wake).ok()?)?;
        let activation = self.server.as_ref()?.map(memory, offset, size);
        Some(activation.and_then(|activation| {
            graph.targets.push(Target { node, activation, wake: wake.try_clone()? });
            Ok(())
        }))
    }

    /// The highest samples of the ports, from the thread of the graph.
    fn peaks(&mut self, id: u64, levels: &[f32]) {
        let Some(server) = &self.server else { return };
        let Some(listener) = self.listeners.get_mut(&id) else { return };
        // It may have been paused or got other ports meanwhile.
        if !listener.graph().running || levels.len() != listener.state.channels.len() {
            return;
        }
        let mut peaks: Vec<f32> = levels.iter().map(|level| level.cbrt()).collect();
        // The volume of a device comes after what is heard here.
        if let Some(node) = server.nodes.get(&listener.node).filter(|node| server.volume_device(node).is_none())
            && let Some(node) = self.nodes.get(node.key)
        {
            let volumes: BTreeMap<_, _> = node.channels.iter().zip(&node.volumes).rev().collect();
            for (peak, channel) in peaks.iter_mut().zip(&listener.state.channels) {
                if let Some(volume) = volumes.get(channel).filter(|volume| ***volume != 0.0) {
                    *peak /= **volume;
                }
            }
        }
        let peak = peaks.iter().copied().fold(0.0, f32::max);
        listener.update(PwPeaks { channels: listener.state.channels.clone(), peaks, peak });
    }
}

/// A link's end, which is made when the server first speaks of it.
fn mix_of(graph: &mut Graph, port: usize, id: u32) -> &mut Mix {
    let index = graph.mixes.iter().position(|mix| (mix.port, mix.id) == (port, id)).unwrap_or_else(|| {
        graph.mixes.push(Mix { port, id, io: None, buffers: Vec::new() });
        graph.mixes.len() - 1
    });
    &mut graph.mixes[index]
}

#[test]
fn a_paused_monitor_keeps_only_the_latest_levels() {
    let (events, receiver) = channel(crate::service::noop_waker());
    let monitor = PwPeakMonitor::new(None, 1, receiver);
    let mut listener = Listener {
        node: 0,
        proxy: 0,
        events,
        state: PwPeaks::default(),
        graph: Arc::default(),
        follower: None,
        config: None,
        ports: Vec::new(),
    };
    for n in 1..=1000 {
        let peak = n as f32 / 1000.;
        listener.update(PwPeaks { peak, peaks: vec![peak], ..Default::default() });
    }
    let changes = monitor.drain().collect::<Vec<_>>();
    assert_eq!(changes, [PwPeaksChange::Peaks(vec![1.]), PwPeaksChange::Peak(1.)]);
    assert_eq!(monitor.drain().count(), 0);
}
