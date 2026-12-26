//! A PipeWire server that has the globals it is given, and notes what is asked of it.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, Mutex};

// The server needs less of it than the client.
#[allow(dead_code)]
#[path = "../../src/pipewire/pod.rs"]
pub mod pod;

use pod::{Pod, dict, string, uint};

pub const PROPS: u32 = 2;
pub const ROUTE: u32 = 13;

/// A message's body as text.
pub fn show(pod: &Pod) -> String {
    let list = |items: &[Pod]| items.iter().map(show).collect::<Vec<_>>().join(" ");
    match pod {
        Pod::None => "null".into(),
        Pod::Bool(value) => value.to_string(),
        Pod::Id(value) => format!("#{value}"),
        Pod::Int(value) => value.to_string(),
        Pod::Long(value) => format!("{value}L"),
        Pod::Float(value) => format!("{value:.4}"),
        Pod::String(value) => format!("{value:?}"),
        Pod::Array(items) => format!("[{}]", list(items)),
        Pod::Struct(items) => format!("({})", list(items)),
        Pod::Object(object) => {
            let properties = object.properties.iter().map(|(key, value)| format!(" {key:#x}={}", show(value)));
            format!("{{{:#x} #{}{}}}", object.kind, object.id, properties.collect::<String>())
        }
        pod => format!("{pod:?}"),
    }
}

#[derive(Clone, Default)]
pub struct Global {
    pub interface: &'static str,
    pub properties: Vec<(String, String)>,
    /// What its info event says, without the properties and parameters.
    pub info: Vec<Pod>,
    pub info_properties: Vec<(String, String)>,
    pub params: BTreeMap<u32, Vec<Pod>>,
    /// For metadata: key, type and value.
    pub metadata: Vec<(String, String, String)>,
}

fn owned(properties: &[(&str, &str)]) -> Vec<(String, String)> {
    properties.iter().map(|(key, value)| ((*key).into(), (*value).into())).collect()
}

impl Global {
    pub fn node(id: u32, properties: &[(&str, &str)], info_properties: &[(&str, &str)], props: Option<Pod>) -> Self {
        let mut all = owned(properties);
        all.extend(owned(info_properties));
        Self {
            interface: "Node",
            properties: owned(properties),
            info: vec![uint(id), uint(2), uint(2), Pod::Long(31), uint(0), uint(0), Pod::Id(3), Pod::None],
            info_properties: all,
            params: BTreeMap::from([(PROPS, props.into_iter().collect())]),
            ..Default::default()
        }
    }

    pub fn device(id: u32, routes: Vec<Pod>) -> Self {
        let properties = owned(&[("device.name", "alsa_card")]);
        Self {
            interface: "Device",
            info: vec![uint(id), Pod::Long(3)],
            info_properties: properties.clone(),
            properties,
            params: BTreeMap::from([(ROUTE, routes)]),
            ..Default::default()
        }
    }

    pub fn link(id: u32, output: u32, input: u32, state: i32) -> Self {
        let nodes = [("link.output.node", output.to_string()), ("link.input.node", input.to_string())];
        let nodes: Vec<_> = nodes.into_iter().map(|(key, value)| (key.to_owned(), value)).collect();
        let ids = [id, output, 1, input, 2].map(uint);
        let rest = [Pod::Long(7), Pod::Int(state), Pod::None, Pod::None];
        Self {
            interface: "Link",
            info: ids.into_iter().chain(rest).collect(),
            info_properties: nodes.clone(),
            properties: nodes,
            ..Default::default()
        }
    }

    pub fn metadata(name: &str) -> Self {
        Self { interface: "Metadata", properties: owned(&[("metadata.name", name)]), ..Default::default() }
    }

    fn info_event(&self) -> Pod {
        let mut fields = self.info.clone();
        fields.push(dict(self.info_properties.iter().cloned()));
        if self.interface != "Link" {
            let params = self.params.iter().filter(|(_, values)| !values.is_empty());
            let mut list = vec![uint(u32::try_from(params.clone().count()).unwrap())];
            list.extend(params.flat_map(|(id, _)| [Pod::Id(*id), Pod::Int(6)]));
            fields.push(Pod::Struct(list));
        }
        Pod::Struct(fields)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Resource {
    Other,
    Registry,
    Global(u32),
}

struct Client {
    socket: UnixStream,
    resources: BTreeMap<u32, Resource>,
    sent_generation: i64,
}

#[derive(Default)]
struct State {
    globals: BTreeMap<u32, Global>,
    clients: Vec<Client>,
    generation: i64,
    seen_generation: i64,
    log: Vec<String>,
}

impl State {
    fn send(&mut self, client: usize, object: u32, opcode: u32, body: &Pod) {
        let mut message = vec![0; 16];
        body.encode(&mut message);
        let client = &mut self.clients[client];
        if client.sent_generation != self.generation {
            client.sent_generation = self.generation;
            let footer = [Pod::Id(0), Pod::Struct(vec![Pod::Long(self.generation)])];
            Pod::Struct(footer.into()).encode(&mut message);
        }
        let size = u32::try_from(message.len() - 16).unwrap();
        message[0..4].copy_from_slice(&object.to_ne_bytes());
        message[4..8].copy_from_slice(&(opcode << 24 | size).to_ne_bytes());
        _ = client.socket.write_all(&message);
    }

    /// Sends an event to everyone who has bound the global.
    fn emit(&mut self, global: u32, opcode: u32, body: &Pod) {
        for client in 0..self.clients.len() {
            let resources = self.clients[client].resources.clone();
            for (object, _) in resources.iter().filter(|(_, resource)| **resource == Resource::Global(global)) {
                self.send(client, *object, opcode, body);
            }
        }
    }

    fn announce(&mut self, client: usize, registry: u32, id: u32) {
        let global = &self.globals[&id];
        let interface = string(&format!("PipeWire:Interface:{}", global.interface));
        let properties = dict(global.properties.iter().cloned());
        let body = Pod::Struct(vec![uint(id), uint(0o700), interface, Pod::Int(3), properties]);
        self.send(client, registry, 0, &body);
    }

    fn each_registry(&mut self, act: impl Fn(&mut Self, usize, u32)) {
        for client in 0..self.clients.len() {
            let resources = self.clients[client].resources.clone();
            for (object, _) in resources.iter().filter(|(_, resource)| **resource == Resource::Registry) {
                act(self, client, *object);
            }
        }
    }

    fn receive(&mut self, client: usize, object: u32, opcode: u32, body: &Pod) {
        let mut fields = body.fields();
        let resource = self.clients[client].resources.get(&object).copied().expect("an object that exists");
        match (object, resource, opcode) {
            // Hello
            (0, _, 1) => {
                let names = ["user", "host", "1.0.5", "pipewire-0"].map(string);
                let mut info = vec![uint(0), uint(77)];
                info.extend(names);
                info.extend([Pod::Long(1), dict([("core.name", "pipewire-0")])]);
                self.send(client, 0, 0, &Pod::Struct(info));
            }
            // Sync
            (0, _, 2) => {
                let body = Pod::Struct(vec![uint(fields.uint().unwrap()), uint(fields.uint().unwrap())]);
                self.send(client, 0, 1, &body);
            }
            (0, _, 3) => self.log.push(format!("pong {}", show(body))),
            // GetRegistry
            (0, _, 5) => {
                let (_, id) = (fields.int(), fields.uint().unwrap());
                self.new_resource(client, id, Resource::Registry);
                for global in self.globals.keys().copied().collect::<Vec<_>>() {
                    self.announce(client, id, global);
                }
            }
            // Destroy
            (0, _, 7) => {
                let id = fields.uint().unwrap();
                match self.clients[client].resources.remove(&id) {
                    Some(Resource::Global(global)) => self.log.push(format!("release {global}")),
                    Some(_) => {}
                    None => {
                        let text = string("unknown resource");
                        self.send(client, 0, 3, &Pod::Struct(vec![uint(0), uint(1), Pod::Int(-2), text]));
                        return;
                    }
                }
                self.send(client, 0, 4, &Pod::Struct(vec![uint(id)]));
            }
            (1, _, 2) => {}
            // Bind
            (_, Resource::Registry, 1) => {
                let (global, interface) = (fields.uint().unwrap(), fields.string().unwrap().unwrap());
                let (version, id) = (fields.int().unwrap(), fields.uint().unwrap());
                self.log.push(format!("bind {global} {interface} {version}"));
                self.new_resource(client, id, Resource::Global(global));
                let state = self.globals[&global].clone();
                if state.interface == "Metadata" {
                    for (key, kind, value) in &state.metadata {
                        let body = Pod::Struct(vec![uint(0), string(key), string(kind), string(value)]);
                        self.send(client, id, 0, &body);
                    }
                } else {
                    self.send(client, id, 0, &state.info_event());
                }
            }
            // EnumParams
            (_, Resource::Global(global), 2) if self.globals[&global].interface != "Metadata" => {
                let (_, param) = (fields.int(), fields.id().unwrap());
                let (start, count) = (fields.uint().unwrap(), fields.uint().unwrap());
                self.log.push(format!("enumerate {global} #{param} {start} {count}"));
                let values = self.globals[&global].params.get(&param).cloned().unwrap_or_default();
                for (index, value) in (0..).zip(values) {
                    let head = [Pod::Int(0), Pod::Id(param), uint(index), uint(index + 1)];
                    self.send(client, object, 1, &Pod::Struct(head.into_iter().chain([value]).collect()));
                }
            }
            (_, Resource::Global(global), 3) => self.log.push(format!("set {global} {}", show(body))),
            // SetProperty
            (_, Resource::Global(global), 1) => {
                self.log.push(format!("metadata {global} {}", show(body)));
                self.emit(global, 0, body);
            }
            _ => self.log.push(format!("method {opcode} of {object} {}", show(body))),
        }
    }

    fn new_resource(&mut self, client: usize, id: u32, resource: Resource) {
        let resources = &mut self.clients[client].resources;
        assert!(id as usize <= resources.len() + 8 && !resources.contains_key(&id), "a new id {id} that leaves no gap");
        resources.insert(id, resource);
    }
}

pub struct FakePipewire(Arc<Mutex<State>>);

impl FakePipewire {
    /// In the runtime directory it is given.
    pub fn start(runtime_dir: &Path, globals: impl IntoIterator<Item = (u32, Global)>) -> Self {
        let state =
            Arc::new(Mutex::new(State { globals: globals.into_iter().collect(), generation: 1, ..Default::default() }));
        let listener = UnixListener::bind(runtime_dir.join("pipewire-0")).unwrap();
        let shared = state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (mut reader, state) = (stream.unwrap(), shared.clone());
                let resources = BTreeMap::from([(0, Resource::Other), (1, Resource::Other)]);
                let client = {
                    let clients = &mut state.lock().unwrap().clients;
                    clients.push(Client { socket: reader.try_clone().unwrap(), resources, sent_generation: 0 });
                    clients.len() - 1
                };
                std::thread::spawn(move || {
                    let mut head = [0; 16];
                    while reader.read_exact(&mut head).is_ok() {
                        let word = |at: usize| u32::from_ne_bytes(head[at..at + 4].try_into().unwrap());
                        let mut payload = vec![0; (word(4) & 0xff_ffff) as usize];
                        reader.read_exact(&mut payload).unwrap();
                        let (body, footer) = Pod::decode(&payload).expect("a pod");
                        let mut state = state.lock().unwrap();
                        if let Some((footer, _)) = Pod::decode(footer) {
                            let mut fields = footer.fields();
                            assert_eq!(fields.id(), Some(0));
                            state.seen_generation = fields.pod().unwrap().fields().long().unwrap();
                        }
                        state.receive(client, word(0), word(4) >> 24, &body);
                    }
                });
            }
        });
        Self(state)
    }

    pub fn add(&self, id: u32, global: Global) {
        let mut state = self.0.lock().unwrap();
        state.generation += 1;
        state.globals.insert(id, global);
        state.each_registry(|state, client, registry| state.announce(client, registry, id));
    }

    /// As the server does it: what is bound goes first.
    pub fn remove(&self, id: u32) {
        let mut state = self.0.lock().unwrap();
        state.generation += 1;
        state.globals.remove(&id);
        for client in 0..state.clients.len() {
            let resources = state.clients[client].resources.clone();
            for (object, _) in resources.iter().filter(|(_, resource)| **resource == Resource::Global(id)) {
                state.clients[client].resources.remove(object);
                state.send(client, 0, 4, &Pod::Struct(vec![uint(*object)]));
            }
        }
        state.each_registry(|state, client, registry| {
            state.send(client, registry, 1, &Pod::Struct(vec![uint(id)]));
        });
    }

    /// Changes a global and sends its info.
    pub fn change(&self, id: u32, change: impl FnOnce(&mut Global)) {
        let mut state = self.0.lock().unwrap();
        let global = state.globals.get_mut(&id).unwrap();
        change(global);
        let event = global.info_event();
        state.emit(id, 0, &event);
    }

    pub fn set_param(&self, id: u32, param: u32, values: Vec<Pod>) {
        self.change(id, |global| _ = global.params.insert(param, values));
    }

    pub fn set_metadata(&self, id: u32, key: &str, kind: &str, value: &str) {
        let body = Pod::Struct(vec![uint(0), string(key), string(kind), string(value)]);
        self.0.lock().unwrap().emit(id, 0, &body);
    }

    /// Sends an event of the core.
    pub fn core_event(&self, opcode: u32, body: Vec<Pod>) {
        let mut state = self.0.lock().unwrap();
        for client in 0..state.clients.len() {
            state.send(client, 0, opcode, &Pod::Struct(body.clone()));
        }
    }

    pub fn hang_up(&self) {
        for client in self.0.lock().unwrap().clients.drain(..) {
            _ = client.socket.shutdown(std::net::Shutdown::Both);
        }
    }

    /// What was asked since the last time.
    pub fn requests(&self) -> String {
        let mut state = self.0.lock().unwrap();
        let mut requests = std::mem::take(&mut state.log);
        order(&mut requests);
        let mut text: String = requests.iter().map(|request| format!("> {request}\n")).collect();
        text += &format!("generation {} of {}\n", state.seen_generation, state.generation);
        text
    }
}

fn order(requests: &mut [String]) {
    // Tracks are separate commands, so one object may be enumerated before the next is bound.
    // Sorting hides no enumerate without a bind: `receive` panics on that.
    let discovery = |s: &str| s.starts_with("bind ") || s.starts_with("enumerate ");
    for batch in requests
        .chunk_by_mut(|a, b| (discovery(a) && discovery(b)) || (a.starts_with("release ") && b.starts_with("release ")))
    {
        batch.sort();
    }
}

#[test]
fn independent_node_tracking_can_overlap() {
    let mut trace = ["bind 40", "enumerate 40", "bind 41", "enumerate 41", "set 40", "bind 30"].map(String::from);
    order(&mut trace);
    assert_eq!(trace, ["bind 40", "bind 41", "enumerate 40", "enumerate 41", "set 40", "bind 30"]);
}
