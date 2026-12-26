// Ported from src/services/pipewire of dux-qt-runtime (LGPL-3.0-only).
use super::*;

pub(super) fn register(e: &Engine) {
    e.register(
        "Quickshell.Services.Pipewire",
        &[],
        &[
            ("PwLinkState", &PW_LINK_STATE),
            ("PwAudioChannel", &PW_AUDIO_CHANNEL),
            ("PwNodeType", &PW_NODE_TYPE),
            ("PwNodePeakMonitor", &PW_NODE_PEAK_MONITOR),
            ("Pipewire", &PIPEWIRE),
            ("PwNodeLinkTracker", &PW_NODE_LINK_TRACKER),
            ("PwNodeAudio", &PW_NODE_AUDIO),
            ("PwNode", &PW_NODE),
            ("PwLink", &PW_LINK),
            ("PwLinkGroup", &PW_LINK_GROUP),
            ("PwObjectTracker", &PW_OBJECT_TRACKER),
        ],
    );
}

class! {
    PW_LINK_STATE "PwLinkState", mod pw_link_state {
        qt: "qs::service::pipewire::PwLinkState";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                -2 => "error",
                -1 => "unlinked",
                0 => "init",
                1 => "negotiating",
                2 => "allocating",
                3 => "paused",
                4 => "active",
                _ => "invalid-state",
            }));
        }
        enums {
            "Enum" {
                Error = -2,
                Unlinked = -1,
                Init = 0,
                Negotiating = 1,
                Allocating = 2,
                Paused = 3,
                Active = 4,
            }
        }
    }
}

class! {
    PW_AUDIO_CHANNEL "PwAudioChannel", mod pw_audio_channel {
        qt: "qs::service::pipewire::PwAudioChannel";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                1 => "N/A",
                2 => "Mono",
                5 => "Front Center",
                3 => "Front Left",
                4 => "Front Right",
                9 => "Front Left Center",
                10 => "Front Right Center",
                23 => "Front Left Wide",
                24 => "Front Right Wide",
                27 => "Front Center High",
                26 => "Front Left High",
                28 => "Front Right High",
                6 => "Low Frequency Effects",
                25 => "Low Frequency Effects 2",
                33 => "Low Frequency Effects Left",
                34 => "Low Frequency Effects Right",
                7 => "Side Left",
                8 => "Side Right",
                11 => "Rear Center",
                12 => "Rear Left",
                13 => "Rear Right",
                21 => "Rear Left Center",
                22 => "Rear Right Center",
                14 => "Top Center",
                16 => "Top Front Center",
                15 => "Top Front Left",
                17 => "Top Front Right",
                29 => "Top Front Left Center",
                30 => "Top Front Right Center",
                31 => "Top Side Left",
                32 => "Top Side Right",
                19 => "Top Rear Center",
                18 => "Top Rear Left",
                20 => "Top Rear Right",
                35 => "Bottom Center",
                36 => "Bottom Left Center",
                37 => "Bottom Right Center",
                4096..=8191 => return Ok(Value::str(format!("Aux {}", arg(a, 0).number() as i32 - 4095))),
                65536.. => return Ok(Value::str(format!("Custom {}", arg(a, 0).number() as i32 - 65535))),
                _ => "Unknown",
            }));
        }
        enums {
            "Enum" {
                Unknown = 0,
                NA = 1,
                Mono = 2,
                FrontCenter = 5,
                FrontLeft = 3,
                FrontRight = 4,
                FrontLeftCenter = 9,
                FrontRightCenter = 10,
                FrontLeftWide = 23,
                FrontRightWide = 24,
                FrontCenterHigh = 27,
                FrontLeftHigh = 26,
                FrontRightHigh = 28,
                LowFrequencyEffects = 6,
                LowFrequencyEffects2 = 25,
                LowFrequencyEffectsLeft = 33,
                LowFrequencyEffectsRight = 34,
                SideLeft = 7,
                SideRight = 8,
                RearCenter = 11,
                RearLeft = 12,
                RearRight = 13,
                RearLeftCenter = 21,
                RearRightCenter = 22,
                TopCenter = 14,
                TopFrontCenter = 16,
                TopFrontLeft = 15,
                TopFrontRight = 17,
                TopFrontLeftCenter = 29,
                TopFrontRightCenter = 30,
                TopSideLeft = 31,
                TopSideRight = 32,
                TopRearCenter = 19,
                TopRearLeft = 18,
                TopRearRight = 20,
                BottomCenter = 35,
                BottomLeftCenter = 36,
                BottomRightCenter = 37,
                AuxRangeStart = 4096,
                AuxRangeEnd = 8191,
                CustomRangeStart = 65536,
            }
        }
    }
}

class! {
    PW_NODE_TYPE "PwNodeType", mod pw_node_type {
        qt: "qs::service::pipewire::PwNodeType";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Untracked",
                17 => "AudioSink",
                9 => "AudioSource",
                25 => "AudioDuplex",
                21 => "AudioOutStream",
                13 => "AudioInStream",
                10 => "VideoSource",
                18 => "VideoSink",
                _ => "Invalid",
            }));
        }
        enums {
            "Flag" {
                Untracked = 0,
                Audio = 1,
                Video = 2,
                Stream = 4,
                Source = 8,
                Sink = 16,
                AudioSink = 17,
                AudioSource = 9,
                AudioDuplex = 25,
                AudioOutStream = 21,
                AudioInStream = 13,
                VideoSource = 10,
                VideoSink = 18,
            }
        }
    }
}

class! {
    PW_NODE_PEAK_MONITOR "PwNodePeakMonitor", mod pw_node_peak_monitor {
        qt: "qs::service::pipewire::PwNodePeakMonitor";
        state: |_| Rc::new(Peak::default());
        props {
            NODE "node": Ty::Object("PwNode");
            ENABLED "enabled": Ty::Bool => Def::Bool(true);
            PEAKS "peaks": Ty::Array, flag::READONLY;
            PEAK "peak": Ty::Real, flag::READONLY;
            CHANNELS "channels": Ty::Array, flag::READONLY;
        }
    }
}

class! {
    PIPEWIRE "Pipewire", mod manager {
        qt: "qs::service::pipewire::Pipewire";
        kind: Kind::Singleton;
        state: |_| Rc::new(Root);
        props {
            NODES "nodes": Ty::Object("ObjectModel"), flag::READONLY;
            LINKS "links": Ty::Object("ObjectModel"), flag::READONLY;
            LINK_GROUPS "linkGroups": Ty::Object("ObjectModel"), flag::READONLY;
            DEFAULT_AUDIO_SINK "defaultAudioSink": Ty::Object("PwNode"), flag::READONLY;
            DEFAULT_AUDIO_SOURCE "defaultAudioSource": Ty::Object("PwNode"), flag::READONLY;
            PREFERRED_DEFAULT_AUDIO_SINK "preferredDefaultAudioSink": Ty::Object("PwNode");
            PREFERRED_DEFAULT_AUDIO_SOURCE "preferredDefaultAudioSource": Ty::Object("PwNode");
            READY "ready": Ty::Bool, flag::READONLY;
        }
    }
}

class! {
    PW_NODE_LINK_TRACKER "PwNodeLinkTracker", mod pw_node_link_tracker {
        qt: "qs::service::pipewire::PwNodeLinkTracker";
        state: |_| Rc::new(LinkTracker::default());
        props {
            NODE "node": Ty::Object("PwNode");
            LINK_GROUPS "linkGroups": Ty::Array, flag::READONLY;
        }
    }
}

class! {
    PW_NODE_AUDIO "PwNodeAudio", mod pw_node_audio {
        qt: "qs::service::pipewire::PwNodeAudioIface";
        kind: Kind::Abstract("PwNodeAudio cannot be created directly");
        state: |_| Rc::new(Audio);
        props {
            MUTED "muted": Ty::Bool;
            VOLUME "volume": Ty::Real;
            CHANNELS "channels": Ty::Array, flag::READONLY;
            VOLUMES "volumes": Ty::Array;
        }
    }
}

class! {
    PW_NODE "PwNode", mod pw_node {
        qt: "qs::service::pipewire::PwNodeIface";
        kind: Kind::Abstract("PwNodes cannot be created directly");
        state: |_| Rc::new(Handle::default());
        props {
            ID "id": Ty::Int, flag::READONLY;
            NAME "name": Ty::String, flag::READONLY;
            DESCRIPTION "description": Ty::String, flag::READONLY;
            NICKNAME "nickname": Ty::String, flag::READONLY;
            IS_SINK "isSink": Ty::Bool, flag::READONLY;
            IS_STREAM "isStream": Ty::Bool, flag::READONLY;
            TYPE "type": Ty::Enum("Flags"), flag::READONLY;
            PROPERTIES "properties": Ty::Var, flag::READONLY;
            AUDIO "audio": Ty::Object("PwNodeAudio"), flag::READONLY;
            READY "ready": Ty::Bool, flag::READONLY;
        }
    }
}

class! {
    PW_LINK "PwLink", mod pw_link {
        qt: "qs::service::pipewire::PwLinkIface";
        kind: Kind::Abstract("PwLinks cannot be created directly");
        state: |_| Rc::new(Handle::default());
        props {
            ID "id": Ty::Int, flag::READONLY;
            TARGET "target": Ty::Object("PwNode"), flag::READONLY;
            SOURCE "source": Ty::Object("PwNode"), flag::READONLY;
            STATE "state": Ty::Enum("Enum"), flag::READONLY;
        }
    }
}

class! {
    PW_LINK_GROUP "PwLinkGroup", mod pw_link_group {
        qt: "qs::service::pipewire::PwLinkGroupIface";
        kind: Kind::Abstract("PwLinkGroups cannot be created directly");
        state: |_| Rc::new(Handle::default());
        props {
            TARGET "target": Ty::Object("PwNode"), flag::READONLY;
            SOURCE "source": Ty::Object("PwNode"), flag::READONLY;
            STATE "state": Ty::Enum("Enum"), flag::READONLY;
        }
    }
}

class! {
    PW_OBJECT_TRACKER "PwObjectTracker", mod pw_object_tracker {
        qt: "qs::service::pipewire::PwObjectTracker";
        state: |_| Rc::new(Tracker::default());
        props {
            OBJECTS "objects": Ty::Array;
        }
    }
}
struct Root;
impl Native for Root {
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        match slot {
            manager::PREFERRED_DEFAULT_AUDIO_SINK => send(o, Command::PreferSink(v.as_object().as_ref().and_then(key))),
            manager::PREFERRED_DEFAULT_AUDIO_SOURCE => {
                send(o, Command::PreferSource(v.as_object().as_ref().and_then(key)))
            }
            _ => return Some(v),
        }
        None
    }
    fn begin(&self, o: &Obj) {
        for slot in [manager::NODES, manager::LINKS, manager::LINK_GROUPS] {
            model(o, slot)
        }
        #[cfg(target_os = "linux")]
        {
            let (env, log) = environment(o);
            listen!(o, api::Pipewire, Rc::new(api::Pipewire::start(&env, &log, o.engine().waker())), linux::receive);
            o.engine().on_poll(linux::poll_monitors);
        }
    }
}

#[derive(Default)]
struct LinkTracker(RefCell<Option<Rc<dux_engine::binding::Binding>>>);
impl Native for LinkTracker {
    fn begin(&self, o: &Obj) {
        observe(o)
    }
    fn leaving(&self, o: &Obj) {
        self.0.take();
        forget(o)
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        use pw_node_link_tracker::*;
        if slot != NODE {
            return;
        }
        self.0.take();
        if o.obj(NODE).is_none() {
            o.set(LINK_GROUPS, Vec::<Value>::new());
            return;
        }
        let e = o.engine();
        let Ok(root) = e.singleton(&e.native_type(&PIPEWIRE)) else { return };
        let Some(model) = root.obj(manager::LINK_GROUPS) else { return };
        let model = model.downgrade();
        let weak = o.downgrade();
        self.0.replace(Some(dux_engine::binding::Binding::effect(o, move || {
            let (Some(o), Some(model)) = (weak.upgrade(), model.upgrade()) else { return };
            let Some(node) = o.obj(NODE) else { return };
            let end = if node.read(pw_node::IS_SINK).truthy() { pw_link_group::TARGET } else { pw_link_group::SOURCE };
            let items = values(&model, &model.read(crate::models::object::VALUES))
                .iter()
                .filter_map(Value::as_object)
                .filter(|g| {
                    g.read(end).as_object().as_ref() == Some(&node)
                        && !g
                            .read(pw_link_group::TARGET)
                            .as_object()
                            .is_some_and(|t| t.state::<Handle>().unwrap().monitor.get())
                })
                .map(Value::from)
                .collect::<Vec<_>>();
            assign_list(&o, LINK_GROUPS, items)
        })));
    }
}

#[test]
fn disconnected() {
    // Recorded from dux-qt-runtime with a private runtime directory and no PipeWire daemon.
    let o = crate::tests::qml(
        r#"import Quickshell.Services.Pipewire
        Scope {
            PwNodeLinkTracker { id: links }
            PwNodePeakMonitor { id: peak }
            PwObjectTracker { id: tracker; objects: [null, peak] }
            property string result: JSON.stringify([Pipewire.ready, Pipewire.nodes.values.length,
                Pipewire.links.values.length, Pipewire.linkGroups.values.length, Pipewire.defaultAudioSink,
                Pipewire.defaultAudioSource, Pipewire.preferredDefaultAudioSink, Pipewire.preferredDefaultAudioSource,
                peak.node, peak.peak, peak.peaks, peak.channels, peak.enabled, links.node, links.linkGroups.length,
                tracker.objects.length, PwAudioChannel.toString(38), PwAudioChannel.toString(4098), PwLinkState.toString(7)])
        }"#,
    );
    assert_eq!(
        &*o.get_named("result").unwrap().text(),
        r#"[false,0,0,0,null,null,null,null,null,0,[],[],true,null,0,2,"Unknown","Aux 3","invalid-state"]"#
    );
    o.destroy();
    o.engine().shut_down();
}

#[cfg(target_os = "linux")]
use dux_services::{model::Key, pipewire as api};
#[cfg(not(target_os = "linux"))]
type Key = u64;

#[derive(Default)]
struct Handle {
    key: Cell<Option<Key>>,
    monitor: Cell<bool>,
}
impl Native for Handle {}
fn key(o: &Obj) -> Option<Key> {
    o.state::<Handle>()?.key.get()
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
enum Command {
    PreferSink(Option<Key>),
    PreferSource(Option<Key>),
    Mute(Key, bool),
    Volumes(Key, Vec<f32>),
    Track(Object, bool),
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Object {
    Node(Key),
    Link(Key),
    Group(Key),
}
#[cfg(not(target_os = "linux"))]
fn send(_: &Obj, _: Command) {}
#[cfg(target_os = "linux")]
fn send(o: &Obj, cmd: Command) {
    let Some(s) = o.engine().provided::<api::Pipewire>() else { return };
    match cmd {
        Command::PreferSink(k) => s.set_default_configured_audio_sink(k),
        Command::PreferSource(k) => s.set_default_configured_audio_source(k),
        Command::Mute(k, v) => s.set_muted(k, v),
        Command::Volumes(k, v) => s.set_volumes(k, v),
        Command::Track(Object::Node(k), true) => s.track_node(k),
        Command::Track(Object::Node(k), false) => s.untrack_node(k),
        Command::Track(Object::Link(k), true) => s.track_link(k),
        Command::Track(Object::Link(k), false) => s.untrack_link(k),
        Command::Track(Object::Group(k), true) => s.track_link_group(k),
        Command::Track(Object::Group(k), false) => s.untrack_link_group(k),
    }
}
struct Audio;
impl Native for Audio {
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        use pw_node_audio::*;
        let node = o.parent()?;
        let key = key(&node)?;
        if !node.flag(pw_node::READY) {
            return None;
        }
        let old = values(o, &o.get(VOLUMES));
        let levels: Vec<f32> = match slot {
            MUTED => {
                if o.flag(MUTED) != v.truthy() {
                    send(o, Command::Mute(key, v.truthy()));
                    return Some(v);
                }
                return None;
            }
            VOLUME => {
                let average = o.num(VOLUME) as f32;
                let desired = (v.number() as f32).max(0.);
                let scale = if average == 0. { 0. } else { desired / average };
                old.iter().map(|n| if scale == 0. { desired } else { n.number() as f32 * scale }).collect()
            }
            VOLUMES => {
                let levels = values(o, &v);
                if levels.len() != old.len() {
                    o.warn("Volume count must match the number of channels");
                    return None;
                }
                levels.iter().map(|n| (n.number() as f32).max(0.)).collect()
            }
            _ => return Some(v),
        };
        if !levels.iter().copied().eq(old.iter().map(|n| n.number() as f32)) {
            send(o, Command::Volumes(key, levels.clone()));
            set_volumes(o, &levels);
        }
        None
    }
}

// Qt reports the new average and channels together, even before the server replies.
fn set_volumes(o: &Obj, volumes: &[f32]) {
    use pw_node_audio::*;
    if volumes.iter().copied().eq(values(o, &o.get(VOLUMES)).iter().map(|n| n.number() as f32)) {
        return;
    }
    let avg = volumes.iter().sum::<f32>() / volumes.len().max(1) as f32;
    o.set_quiet(VOLUME, f64::from(avg));
    o.set_quiet(VOLUMES, volumes.iter().map(|n| Value::from(f64::from(*n))).collect::<Vec<_>>());
    o.announce(VOLUMES);
    o.announce(VOLUME);
}

fn object(o: &Obj) -> Option<Object> {
    let k = key(o)?;
    if o.is_class(&PW_NODE) {
        Some(Object::Node(k))
    } else if o.is_class(&PW_LINK) {
        Some(Object::Link(k))
    } else if o.is_class(&PW_LINK_GROUP) {
        Some(Object::Group(k))
    } else {
        None
    }
}

use std::collections::{BTreeMap, HashMap};
#[derive(Default)]
struct Subscriptions {
    tracked: RefCell<HashMap<Object, usize>>,
    observers: RefCell<BTreeMap<u64, dux_engine::WeakObj>>,
}
fn adjust<K: Copy + Eq + std::hash::Hash>(map: &RefCell<HashMap<K, usize>>, key: K, add: bool) -> bool {
    let mut counts = map.borrow_mut();
    let count = counts.entry(key).or_default();
    if add {
        *count += 1;
        *count == 1
    } else {
        *count = count.saturating_sub(1);
        if *count == 0 {
            counts.remove(&key);
            true
        } else {
            false
        }
    }
}
#[derive(Default)]
struct Tracker(RefCell<Vec<Object>>);
impl Tracker {
    fn replace(&self, o: &Obj, next: Vec<Object>) {
        let s = o.engine().provided_or(Subscriptions::default);
        let old = self.0.replace(next.clone());
        for key in next {
            if adjust(&s.tracked, key, true) {
                send(o, Command::Track(key, true))
            }
        }
        for key in old {
            if adjust(&s.tracked, key, false) {
                send(o, Command::Track(key, false))
            }
        }
    }
}

impl Native for Tracker {
    fn begin(&self, o: &Obj) {
        observe(o)
    }
    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        let keys = values(o, &o.get(pw_object_tracker::OBJECTS))
            .iter()
            .filter_map(Value::as_object)
            .filter_map(|v| object(&v))
            .collect();
        self.replace(o, keys);
    }
    fn leaving(&self, o: &Obj) {
        self.replace(o, Vec::new());
        forget(o)
    }
}

fn observe(o: &Obj) {
    o.engine().provided_or(Subscriptions::default).observers.borrow_mut().insert(o.id(), o.downgrade());
}
fn forget(o: &Obj) {
    o.engine().provided_or(Subscriptions::default).observers.borrow_mut().remove(&o.id());
}
#[cfg(target_os = "linux")]
fn observers(e: &Engine) -> Vec<Obj> {
    e.provided_or(Subscriptions::default).observers.borrow().values().filter_map(dux_engine::WeakObj::upgrade).collect()
}
#[derive(Default)]
struct Peak {
    tracker: Tracker,
    #[cfg(target_os = "linux")]
    stream: RefCell<Option<Rc<api::PwPeakMonitor>>>,
}
impl Native for Peak {
    fn begin(&self, o: &Obj) {
        observe(o)
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        use pw_node_peak_monitor::*;
        if !matches!(slot, NODE | ENABLED) {
            return;
        }
        let node = o.obj(NODE);
        #[cfg(target_os = "linux")]
        self.stream.take();
        // Disabling the meter releases the stream but keeps the node tracked.
        self.tracker.replace(o, node.as_ref().and_then(object).into_iter().collect());
        set_numbers(o, PEAKS, []);
        set_numbers(o, CHANNELS, []);
        o.set(PEAK, 0.);
        #[cfg(target_os = "linux")]
        if o.flag(ENABLED)
            && let Some(n) = node
            && n.obj(pw_node::AUDIO).is_some()
            && let Some(k) = key(&n)
            && let Some(s) = o.engine().provided::<api::Pipewire>()
        {
            self.stream.replace(Some(Rc::new(s.monitor_peaks(k, o.engine().waker()))));
        }
    }
    fn leaving(&self, o: &Obj) {
        #[cfg(target_os = "linux")]
        self.stream.take();
        self.tracker.replace(o, Vec::new());
        forget(o);
    }
}
fn set_numbers(o: &Obj, slot: Slot, numbers: impl IntoIterator<Item = f64>) {
    let list = numbers.into_iter().map(Value::from).collect::<Vec<_>>();
    if !has_rows(o, slot, &list) {
        publish(o, slot, list)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use dux_services::{model::ModelEvent, service::Observed};
    use keyed::relation;
    use manager::*;

    pub(super) fn poll_monitors(e: &Engine) {
        use pw_node_peak_monitor::*;
        for o in observers(e) {
            let Some(meter) = o.state::<Peak>() else { continue };
            let Some(stream) = meter.stream.borrow().clone() else { continue };
            for event in stream.drain() {
                let weak = o.downgrade();
                let source = Rc::downgrade(&stream);
                e.later(move || {
                    let Some(o) = weak.upgrade() else { return };
                    // Ignore frames from a previous node or a disabled meter.
                    if source.upgrade().is_none() {
                        return;
                    }
                    match event {
                        api::PwPeaksChange::Channels(v) => {
                            set_numbers(&o, CHANNELS, v.into_iter().map(|c| f64::from(c.0)))
                        }
                        api::PwPeaksChange::Peaks(v) => set_numbers(&o, PEAKS, v.into_iter().map(f64::from)),
                        api::PwPeaksChange::Peak(v) => o.set(PEAK, f64::from(v)),
                    }
                });
            }
        }
    }
    fn forget_row(row: &Obj) {
        for o in observers(row.engine()) {
            if o.is_class(&PW_OBJECT_TRACKER) {
                let slot = pw_object_tracker::OBJECTS;
                let mut list = values(&o, &o.get(slot));
                let len = list.len();
                list.retain(|v| v.as_object().as_ref() != Some(row));
                if list.len() != len {
                    o.set(slot, list)
                }
            } else {
                let slot = if o.is_class(&PW_NODE_PEAK_MONITOR) {
                    pw_node_peak_monitor::NODE
                } else {
                    pw_node_link_tracker::NODE
                };
                if o.obj(slot).as_ref() == Some(row) {
                    o.set(slot, Value::Null)
                }
            }
        }
    }
    fn apply<T: Observed>(
        root: &Obj,
        slot: Slot,
        class: &'static Class,
        event: ModelEvent<T>,
        fill: fn(&Obj, T),
        change: fn(&Obj, T::Change),
    ) {
        match &event {
            ModelEvent::Added { key, .. } => {
                keyed::object(root, class, *key).state::<Handle>().unwrap().key.set(Some(*key))
            }
            ModelEvent::Removed(key) => forget_row(&keyed::object(root, class, *key)),
            _ => {}
        }
        keyed::apply(root, slot, class, event, fill, change);
    }
    pub(super) fn receive(root: &Obj, event: api::PwEvent) {
        use api::{PwEvent::*, PwStatusChange::*};
        match event {
            Node(v) => apply(root, NODES, &PW_NODE, v, fill_node, change_node),
            Link(v) => apply(root, LINKS, &PW_LINK, v, fill_link, change_link),
            LinkGroup(v) => apply(root, LINK_GROUPS, &PW_LINK_GROUP, v, fill_group, change_group),
            Changed(status) => {
                let (slot, k) = match status {
                    Ready(v) => return root.set(READY, v),
                    DefaultAudioSink(k) => (DEFAULT_AUDIO_SINK, k),
                    DefaultAudioSource(k) => (DEFAULT_AUDIO_SOURCE, k),
                    DefaultConfiguredAudioSink(k) => (PREFERRED_DEFAULT_AUDIO_SINK, k),
                    DefaultConfiguredAudioSource(k) => (PREFERRED_DEFAULT_AUDIO_SOURCE, k),
                };
                publish(root, slot, k.map_or(Value::Null, |key| keyed::object(root, &PW_NODE, key).into()))
            }
        }
    }
    projection! { fill_node, change_node, PwNode, PwNodeChange, |o, v| {
        id / Id => o.set(pw_node::ID, v as i32);
        name / Name => o.set(pw_node::NAME, v);
        description / Description => o.set(pw_node::DESCRIPTION, v);
        nickname / Nickname => o.set(pw_node::NICKNAME, v);
        node_type / Type => {
            o.set(pw_node::TYPE, i32::from(v.0));
            o.set(pw_node::IS_STREAM, v.contains(api::PwNodeType::STREAM));
            o.set(pw_node::IS_SINK, v.contains(api::PwNodeType::SINK));
            if v.contains(api::PwNodeType::AUDIO) && o.obj(pw_node::AUDIO).is_none() {
                o.set(pw_node::AUDIO, child(o, &PW_NODE_AUDIO))
            }
        };
        is_monitor / IsMonitor => o.state::<Handle>().unwrap().monitor.set(v);
        properties / Properties => {
            let fields = v.iter().map(|(k, v)| (k.as_str(), Value::str(v))).collect::<Vec<_>>();
            o.set(pw_node::PROPERTIES, o.engine().js().object(&fields))
        };
        muted / Muted => if let Some(a) = o.obj(pw_node::AUDIO) { publish(&a, pw_node_audio::MUTED, v) };
        channels / Channels => if let Some(a) = o.obj(pw_node::AUDIO) { set_numbers(&a, pw_node_audio::CHANNELS, v.into_iter().map(|c| f64::from(c.0))) };
        volumes / Volumes => if let Some(a) = o.obj(pw_node::AUDIO) { set_volumes(&a, &v) };
        ready / Ready => o.set(pw_node::READY, v);
    }}
    projection! { fill_link, change_link, PwLink, PwLinkChange, |o, v| {
        id / Id => o.set(pw_link::ID, v as i32);
        source / Source => o.set(pw_link::SOURCE, relation(o, &PW_NODE, v));
        target / Target => o.set(pw_link::TARGET, relation(o, &PW_NODE, v));
        state / State => o.set(pw_link::STATE, v as i32);
    }}
    projection! { fill_group, change_group, PwLinkGroup, PwLinkGroupChange, |o, v| {
        source / Source => o.set(pw_link_group::SOURCE, relation(o, &PW_NODE, v));
        target / Target => o.set(pw_link_group::TARGET, relation(o, &PW_NODE, v));
        state / State => o.set(pw_link_group::STATE, v as i32);
    }}
}
