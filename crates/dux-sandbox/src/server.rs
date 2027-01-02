//! The Wayland server a worker's windows are on. Each worker has one of its own, on the host's thread.

mod clipboard;
mod dmabuf;
mod fence;
mod layer;
pub mod limits;
mod objects;
mod output;
mod region;
mod seat;
mod shm;
mod surface;
#[cfg(test)]
mod tests;
mod wire;
mod xdg;

use std::collections::BTreeMap;
use std::io;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, Weak};
use std::time::{Duration, Instant};

use rune_wayland::__bindings::ArgType;
use rune_wayland::__bindings::all::{wl_callback, wl_display, wl_fixes, wl_registry};
use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};

use self::clipboard::{Clipboard, Source};
use self::dmabuf::{Formats, Params, Uses};
use self::layer::LayerWindow;
use self::objects::{Entry, Object, Objects};
use self::output::Output;
use self::seat::Seat;
use self::shm::{Held, Pool};
use self::surface::Surface;
use self::wire::{Arg, Broken, Input, Output as Unsent, Request};
use self::xdg::{Popup, Toplevel, Window};
use crate::reactor::{Interest, Key, Scope, Timer, Watched, What};
use crate::socket::Socket;
use crate::window::{self, Gpu, GpuBuffer, Keyboard, Placement, Screen, WindowEvent, WindowOrder};

/// What a worker gets done before others have their turn.
const REQUESTS: usize = 128;
/// Bytes of pictures copied after which the turn ends. The picture that reaches this is copied whole, up to the 64 MiB of
/// the largest there can be: other workers wait for that long, the user interface never does.
const COPIED: i64 = 16 << 20;

#[derive(Debug)]
pub struct Settings {
    pub gpu: Option<Gpu>,
    pub layer_surfaces: bool,
    pub screens: Vec<Screen>,
    pub keyboard: Option<Keyboard>,
    pub scale: f64,
    pub windows_hidden: bool,
}

#[derive(Debug)]
pub enum ServerEvent {
    Window(WindowEvent),
    /// The user had the worker copy this.
    Copied(String),
}

/// Why a worker was disconnected, for the log. Empty if it hung up.
#[derive(Debug)]
pub struct Disconnected(pub String);

/// Why a request isn't done.
#[derive(Debug)]
enum Fault {
    /// The worker broke the protocol, at this object of its and with this of its errors.
    Protocol {
        object: u32,
        code: u32,
        text: &'static str,
    },
    /// It went over a limit of ours.
    Limit(&'static str),
    Gone,
}

type Done<T = ()> = Result<T, Fault>;

impl From<Broken> for Fault {
    fn from(broken: Broken) -> Self {
        match broken {
            Broken::Gone => Self::Gone,
            Broken::Rule(text) => Self::Limit(text),
        }
    }
}

fn wrong<T>(object: u32, code: impl Into<u32>, text: &'static str) -> Done<T> {
    Err(Fault::Protocol { object, code: code.into(), text })
}

/// A request and what is left to take of its arguments, which are what its signature says.
struct Call {
    id: u32,
    version: u32,
    opcode: u16,
    args: std::vec::IntoIter<Arg>,
}

impl Call {
    fn next(&mut self) -> Done<Arg> {
        self.args.next().ok_or(Fault::Limit("a request without its arguments"))
    }

    fn int(&mut self) -> Done<i32> {
        match self.next()? {
            Arg::Int(value) | Arg::Fixed(value) => Ok(value),
            _ => self.odd(),
        }
    }

    fn uint(&mut self) -> Done<u32> {
        match self.next()? {
            Arg::Uint(value) | Arg::New(value) => Ok(value),
            _ => self.odd(),
        }
    }

    fn text(&mut self) -> Done<String> {
        match self.next()? {
            Arg::Text(text) => Ok(text.unwrap_or_default()),
            _ => self.odd(),
        }
    }

    fn file(&mut self) -> Done<OwnedFd> {
        match self.next()? {
            Arg::File(file) => Ok(file),
            _ => self.odd(),
        }
    }

    /// `None` where the worker named none.
    fn object(&mut self, objects: &Objects) -> Done<Option<Object>> {
        match self.next()? {
            Arg::Object(id) => Ok(objects.get(id).map(|entry| entry.object)),
            _ => self.odd(),
        }
    }

    fn surface(&mut self, objects: &Objects) -> Done<window::Key> {
        match self.object(objects)? {
            Some(Object::Surface(key)) => Ok(key),
            _ => self.odd(),
        }
    }

    fn odd<T>(&self) -> Done<T> {
        wrong(self.id, wl_display::Error::InvalidMethod, "not the arguments of the request")
    }

    fn wrong<T>(&self, code: impl Into<u32>, text: &'static str) -> Done<T> {
        wrong(self.id, code, text)
    }
}

/// What happens at some time, unless it is put off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Deadline {
    /// The copies that no surface shows are dropped.
    Spares,
    /// What the worker copied is read, which was too soon before.
    Copy,
    /// The worker had its time to write what it copied.
    Reading,
    /// The worker had its time to read some of what was pasted.
    Writing,
    /// The oldest of what was pasted can't be asked for any more.
    Pasted,
}

/// A number no surface, window or picture had before, of any worker.
fn fresh() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// Milliseconds, for events.
fn time() -> u32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u32
}

/// A file in memory that nobody can change, for workers to map.
fn sealed(name: &str, bytes: &[u8]) -> Option<OwnedFd> {
    let file = memfd_create(name, MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING).ok()?;
    let mut left = bytes;
    while !left.is_empty() {
        let count = rustix::io::write(&file, left).ok().filter(|count| *count > 0)?;
        left = left.get(count..)?;
    }
    fcntl_add_seals(&file, SealFlags::SEAL | SealFlags::SHRINK | SealFlags::GROW | SealFlags::WRITE).ok()?;
    Some(file)
}

const TOO_FAST: &str = "committing faster than frames can be shown";

pub struct Server {
    scope: Scope,
    socket: Watched<Socket>,
    input: Input,
    out: Unsent,
    /// A turn was asked for, for requests that are read but not done.
    more: bool,
    held: bool,
    /// Bytes copied in this turn.
    copied: i64,
    timer: Timer,
    deadlines: Vec<(Instant, Deadline)>,
    events: Vec<ServerEvent>,

    objects: Objects,
    serial: u32,
    second: u64,
    /// In that second, and what counts as some.
    commits: u32,
    frames: u32,
    /// The most windows that were shown at once in this second.
    shown: u32,
    memory: Held,
    /// Of its buffers.
    files: Held,

    regions: BTreeMap<window::Key, region::Region>,
    surfaces: BTreeMap<window::Key, Surface>,
    pools: BTreeMap<window::Key, Pool>,
    buffers: BTreeMap<window::Key, shm::Buffer>,
    positioners: BTreeMap<window::Key, Placement>,
    windows: BTreeMap<window::Key, Window>,
    toplevels: BTreeMap<window::Key, Toplevel>,
    popups: BTreeMap<window::Key, Popup>,
    layers: BTreeMap<window::Key, LayerWindow>,
    windows_hidden: bool,
    seat: Seat,
    sources: BTreeMap<window::Key, Source>,
    clipboard: Clipboard,
    outputs: Vec<Output>,
    /// The name the next screen gets.
    next_output: u32,
    layer_surfaces: bool,
    /// Of the GPU, if the worker has one.
    formats: Option<Formats>,
    params: BTreeMap<window::Key, Params>,
    /// All that are left, also where the worker destroyed them.
    gpu_buffers: Vec<Weak<GpuBuffer>>,
    uses: Uses,
    /// What a new surface is told, in 120ths.
    scale: u32,
}

impl Server {
    pub fn new(scope: Scope, socket: OwnedFd, settings: Settings) -> io::Result<Self> {
        let socket = scope.watch(Socket::from(socket), Interest::READ)?;
        let uses = Uses::new(scope.listen());
        let mut server = Self {
            timer: scope.timer(),
            scope,
            socket,
            input: Input::default(),
            out: Unsent::default(),
            more: false,
            held: false,
            copied: 0,
            deadlines: Vec::new(),
            events: Vec::new(),
            objects: Objects::new(),
            serial: 0,
            second: 0,
            commits: 0,
            frames: 0,
            shown: 0,
            memory: Held::default(),
            files: Held::default(),
            regions: BTreeMap::new(),
            surfaces: BTreeMap::new(),
            pools: BTreeMap::new(),
            buffers: BTreeMap::new(),
            positioners: BTreeMap::new(),
            windows: BTreeMap::new(),
            toplevels: BTreeMap::new(),
            popups: BTreeMap::new(),
            layers: BTreeMap::new(),
            windows_hidden: settings.windows_hidden,
            seat: Seat::default(),
            sources: BTreeMap::new(),
            clipboard: Clipboard::default(),
            outputs: Vec::new(),
            next_output: objects::OUTPUTS,
            layer_surfaces: settings.layer_surfaces,
            formats: settings.gpu.as_ref().and_then(Formats::new),
            params: BTreeMap::new(),
            gpu_buffers: Vec::new(),
            uses,
            scale: surface::preferred(settings.scale),
        };
        server.offer_screens(settings.screens);
        server.keyboard_changed(settings.keyboard);
        Ok(server)
    }

    /// Does at most one turn's worth of work, and asks the reactor for another if there is more.
    pub fn happened(&mut self, key: Key, what: What, events: &mut Vec<ServerEvent>) -> Result<(), Disconnected> {
        let done = if key == self.socket.key() {
            self.turn(what)
        } else if key == self.timer.key() {
            self.due()
        } else if key == self.uses.listener.key() {
            self.uses_ended();
            Ok(())
        } else {
            self.piped(key);
            self.drawn(key)
        };
        self.finish(done, events)
    }

    /// Leaves what the worker sends where it is, while the user interface has enough to take.
    pub fn hold(&mut self, hold: bool) -> io::Result<()> {
        self.held = hold;
        if !hold {
            self.soon();
        }
        self.wait()
    }

    pub fn order(&mut self, order: WindowOrder, events: &mut Vec<ServerEvent>) -> Result<(), Disconnected> {
        let mut done = Ok(());
        match order {
            WindowOrder::Resize { window, size } => self.resize(window, size),
            WindowOrder::Activated { window, activated } => self.activate(window, activated),
            WindowOrder::LayerSize { window, size } => self.resize_layer(window, size),
            WindowOrder::Close { window } => self.close(window),
            WindowOrder::Scale { surface, scale } => self.set_scale(surface, scale),
            WindowOrder::Entered { surface, screen } => self.enter(surface, screen.as_deref()),
            WindowOrder::Input { surface, input } => done = self.input(surface, input),
        }
        // Sent in a turn of its own, together with what else is ordered before that.
        self.soon();
        self.tell(done, events)
    }

    /// Answers the frame callbacks up to a commit of a surface.
    pub fn presented(&mut self, surface: window::Key, commit: u64) -> Result<(), Disconnected> {
        self.soon();
        self.frames_done(surface, commit);
        Ok(())
    }

    pub fn set_keyboard(&mut self, keyboard: Option<Keyboard>) -> Result<(), Disconnected> {
        self.soon();
        self.keyboard_changed(keyboard);
        Ok(())
    }

    pub fn clipboard_changed(&mut self) -> Result<(), Disconnected> {
        self.clipboard.has_changed = true;
        Ok(())
    }

    pub fn set_screens(&mut self, screens: Vec<Screen>) -> Result<(), Disconnected> {
        self.soon();
        self.offer_screens(screens);
        Ok(())
    }

    /// Dismisses its popups and closes none of its windows.
    pub fn set_windows_hidden(&mut self, hidden: bool, events: &mut Vec<ServerEvent>) -> Result<(), Disconnected> {
        self.soon();
        self.hide_windows(hidden);
        self.tell(Ok(()), events)
    }

    /// Asks for a turn.
    fn soon(&self) {
        self.scope.again(self.socket.key());
    }

    fn wait(&mut self) -> io::Result<()> {
        self.socket.wait_for(Interest { read: !self.held, write: !self.out.is_empty(), end: true })
    }

    fn turn(&mut self, what: What) -> Done {
        if let What::Ready { readable, gone: true, .. } = what
            && (self.held || !readable)
        {
            return Err(Fault::Gone);
        }
        // What is left from the last turn has one coming.
        if self.held || (self.more && what != What::Again) {
            return Ok(());
        }
        self.more = false;
        if matches!(what, What::Ready { readable: true, .. }) {
            self.input.receive(&self.socket)?;
        }
        self.copied = 0;
        for _ in 0..REQUESTS {
            let Some(request) = self.input.take()? else { break };
            self.dispatch(&request)?;
            if self.copied >= COPIED {
                break;
            }
        }
        if self.input.has_more() {
            self.more = true;
            self.soon();
        }
        Ok(())
    }

    /// Hands over what came of something and sends the worker its events.
    fn finish(&mut self, done: Done, events: &mut Vec<ServerEvent>) -> Result<(), Disconnected> {
        let done = done.and_then(|()| {
            self.out.flush(&*self.socket)?;
            self.wait().map_err(|_| Fault::Gone)
        });
        self.tell(done, events)
    }

    fn tell(&mut self, done: Done, events: &mut Vec<ServerEvent>) -> Result<(), Disconnected> {
        events.append(&mut self.events);
        let (object, code, text) = match done {
            Ok(()) => return Ok(()),
            Err(Fault::Gone) => return Err(Disconnected(String::new())),
            Err(Fault::Limit(text)) => (objects::DISPLAY, wl_display::Error::Implementation.into(), text),
            Err(Fault::Protocol { object, code, text }) => (object, code, text),
        };
        let name = self.objects.get(object).map_or("an object", |entry| entry.object.interface().name);
        self.out.event(objects::DISPLAY, wl_display::EVT_ERROR_OPCODE).uint(object).uint(code).text(text).done();
        // As far as there is room: it is over anyway.
        let _ = self.out.flush(&*self.socket);
        Err(Disconnected(if object == objects::DISPLAY { text.into() } else { format!("{name}: {text}") }))
    }

    fn say(&mut self, event: WindowEvent) {
        self.events.push(ServerEvent::Window(event));
    }

    fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1).max(1);
        self.serial
    }

    fn count_from_now(&mut self) {
        let second = u64::from(time() / 1000);
        if second != self.second {
            (self.second, self.commits, self.frames, self.shown) = (second, 0, 0, 0);
        }
    }

    /// Counts a commit by itself. Each window can have one for every frame of its screen.
    fn count_frame(&mut self) -> Done {
        self.count_from_now();
        self.frames += 1;
        let shown = self.surfaces.values().filter(|surface| surface.shows).count().min(limits::SHOWN);
        // One that is gone by now had its frames as well.
        self.shown = self.shown.max(shown as u32);
        if self.frames > limits::COMMITS_PER_SECOND.max(limits::COMMITS_PER_SHOWN * self.shown) {
            return Err(Fault::Limit(TOO_FAST));
        }
        Ok(())
    }

    /// Counts what costs the shell as much as some commits.
    fn count(&mut self, commits: u32) -> Done {
        self.count_from_now();
        self.commits = self.commits.saturating_add(commits);
        if self.commits > limits::COMMITS_PER_SECOND {
            return Err(Fault::Limit(TOO_FAST));
        }
        Ok(())
    }

    fn set_deadline(&mut self, what: Deadline, after: Option<Duration>) {
        self.deadlines.retain(|(_, other)| *other != what);
        self.deadlines.extend(after.map(|after| (Instant::now() + after, what)));
        self.timer.set(self.deadlines.iter().map(|(at, _)| *at).min());
    }

    fn due(&mut self) -> Done {
        let now = Instant::now();
        let (due, later) = std::mem::take(&mut self.deadlines).into_iter().partition(|(at, _)| *at <= now);
        self.deadlines = later;
        for (_, what) in Vec::from_iter::<Vec<_>>(due) {
            match what {
                Deadline::Spares => self.drop_spares(),
                Deadline::Copy => self.read_copy(),
                Deadline::Reading => self.stop_reading(),
                Deadline::Writing => self.stop_writing(),
                Deadline::Pasted => self.forget_old_pastes(),
            }
        }
        self.timer.set(self.deadlines.iter().map(|(at, _)| *at).min());
        Ok(())
    }

    fn dispatch(&mut self, request: &Request) -> Done {
        let Some(Entry { object, version }) = self.objects.get(request.object) else {
            return wrong(
                objects::DISPLAY,
                wl_display::Error::InvalidObject,
                "a request to an object that isn't there",
            );
        };
        let interface = object.interface();
        let invalid = |text| wrong(request.object, wl_display::Error::InvalidMethod, text);
        let message = interface.requests.get(usize::from(request.opcode));
        let Some(message) = message.filter(|message| message.since <= version) else {
            return invalid("not a request the object has");
        };
        // The interface and version of what is bound are in the message, though not in the table.
        let signature = match object {
            Object::Registry => &[ArgType::Uint, ArgType::Str(false), ArgType::Uint, ArgType::NewId],
            _ => message.signature,
        };
        let Some(args) = self.input.arguments(request, signature) else {
            return invalid("not the arguments of the request");
        };
        let mut interfaces = message.arg_interfaces.iter();
        for arg in &args {
            let Arg::Object(id) = arg else { continue };
            let wanted = interfaces.next().map(|interface| interface.name);
            if *id != 0 && self.objects.get(*id).map(|entry| entry.object.interface().name) != wanted {
                return invalid("an object that isn't there or of another kind");
            }
        }

        let mut call = Call { id: request.object, version, opcode: request.opcode, args: args.into_iter() };
        let call = &mut call;
        match object {
            Object::Display => self.display(call)?,
            Object::Registry => self.bind(call)?,
            Object::Fixes => self.fixes(call)?,
            Object::Compositor => self.compositor(call)?,
            Object::Region(key) => self.region(key, call)?,
            Object::Surface(key) => self.surface(key, call)?,
            Object::Shm => self.shm(call)?,
            Object::Pool(key) => self.pool(key, call)?,
            Object::Buffer(key) => self.buffer_gone(key),
            Object::Viewporter => self.viewporter(call)?,
            Object::Viewport(key) => self.viewport(key, call)?,
            Object::Scales => self.scales(call)?,
            Object::Scale(key) => self.scale_gone(key),
            Object::Seat => self.seat(call)?,
            Object::Pointer => self.pointer(call)?,
            Object::Cursors => self.cursors(call)?,
            Object::Cursor => self.cursor(call)?,
            Object::Windows => self.windows(call)?,
            Object::Positioner(key) => self.positioner(key, call)?,
            Object::Window(key) => self.window(key, call)?,
            Object::Toplevel(key) => self.toplevel(key, call)?,
            Object::Popup(key) => self.popup(key, call)?,
            Object::Layers => self.layers(call)?,
            Object::Layer(key) => self.layer(key, call)?,
            Object::Transfers => self.transfers(call)?,
            Object::Clipboard => self.clipboard(call)?,
            Object::Source(key) => self.source(key, call)?,
            Object::Offer(paste) => self.data_offer(paste, call)?,
            Object::Dmabuf => self.dmabuf(call)?,
            Object::Params(key) => self.params(key, call)?,
            // Nothing but releasing them.
            Object::Feedback | Object::Output(_) | Object::Callback | Object::Keyboard => {}
        }
        if message.is_destructor {
            self.forget(request.object);
        }
        Ok(())
    }

    fn create(&mut self, id: u32, object: Object, version: u32) -> Done {
        if self.objects.is_full() {
            return Err(Fault::Limit("too many protocol objects"));
        }
        if !self.objects.insert(id, Entry { object, version }) {
            return wrong(objects::DISPLAY, wl_display::Error::InvalidObject, "not a number for a new object");
        }
        Ok(())
    }

    /// An object is gone, and the worker can have its number again.
    fn forget(&mut self, id: u32) {
        if self.objects.remove(id).is_some() && id < objects::SERVER {
            self.out.event(objects::DISPLAY, wl_display::EVT_DELETE_ID_OPCODE).uint(id).done();
        }
    }

    fn call_back(&mut self, id: u32, value: u32) {
        self.out.event(id, wl_callback::EVT_DONE_OPCODE).uint(value).done();
        self.forget(id);
    }

    fn display(&mut self, call: &mut Call) -> Done {
        let id = call.uint()?;
        if call.opcode == wl_display::REQ_SYNC_OPCODE {
            self.create(id, Object::Callback, 1)?;
            let serial = self.next_serial();
            self.call_back(id, serial);
            return Ok(());
        }
        self.create(id, Object::Registry, 1)?;
        for (name, version, object) in self.globals() {
            self.offer(id, name, version, object);
        }
        Ok(())
    }

    fn offer(&mut self, registry: u32, name: u32, version: u32, object: Object) {
        let event = self.out.event(registry, wl_registry::EVT_GLOBAL_OPCODE);
        event.uint(name).text(object.interface().name).uint(version).done();
    }

    fn globals(&self) -> Vec<(u32, u32, Object)> {
        let always = (1..).zip(objects::ALWAYS).map(|(name, (version, object))| (name, version, object));
        let outputs = self.outputs.iter().map(|output| (output.name, objects::OUTPUT_VERSION, output.object()));
        let dmabuf = self.formats.as_ref().map(|_| objects::DMABUF);
        always.chain(self.layer_surfaces.then_some(objects::LAYERS)).chain(dmabuf).chain(outputs).collect()
    }

    fn bind(&mut self, call: &mut Call) -> Done {
        let (name, interface, version, id) = (call.uint()?, call.text()?, call.uint()?, call.uint()?);
        let offered = self.globals().into_iter().find(|global| global.0 == name);
        // One for a screen that went while the worker asked for it is an output that is nowhere.
        let was_there = (objects::OUTPUTS..self.next_output).contains(&name);
        let offered = offered.or(was_there.then_some((name, objects::OUTPUT_VERSION, Object::Output(name))));
        let Some((_, newest, object)) = offered.filter(|(_, _, object)| object.interface().name == interface) else {
            return call.wrong(wl_display::Error::InvalidObject, "not something that is offered");
        };
        if !(1..=newest).contains(&version) {
            return call.wrong(wl_display::Error::InvalidObject, "not a version that is offered");
        }
        self.create(id, object, version)?;
        match object {
            Object::Shm => self.shm_bound(id),
            Object::Seat => self.seat_bound(id, version),
            Object::Dmabuf => self.dmabuf_bound(id, version),
            Object::Output(name) => self.output_bound(id, version, name),
            _ => {}
        }
        Ok(())
    }

    fn fixes(&mut self, call: &mut Call) -> Done {
        if call.opcode == wl_fixes::REQ_DESTROY_REGISTRY_OPCODE
            && let Arg::Object(registry) = call.next()?
        {
            self.forget(registry);
        }
        Ok(())
    }
}
