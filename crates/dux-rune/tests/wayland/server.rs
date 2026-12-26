//! A compositor that shows nothing: it answers a client as a real one does, and keeps what it was told.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use wayland_protocols::ext::session_lock::v1::server::ext_session_lock_surface_v1::ExtSessionLockSurfaceV1;
use wayland_protocols::wp::{
    fractional_scale::v1::server::{
        wp_fractional_scale_manager_v1::{self, WpFractionalScaleManagerV1},
        wp_fractional_scale_v1::WpFractionalScaleV1,
    },
    linux_dmabuf::zv1::server::{
        zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1},
        zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1},
    },
    presentation_time::server::{
        wp_presentation::{self, WpPresentation},
        wp_presentation_feedback::{self, WpPresentationFeedback},
    },
    viewporter::server::{
        wp_viewport::{self, WpViewport},
        wp_viewporter::{self, WpViewporter},
    },
};
use wayland_protocols::xdg::{
    decoration::zv1::server::{
        zxdg_decoration_manager_v1::{self, ZxdgDecorationManagerV1},
        zxdg_toplevel_decoration_v1::{self, Mode, ZxdgToplevelDecorationV1},
    },
    shell::server::{
        xdg_surface::{self, XdgSurface},
        xdg_toplevel::{self, XdgToplevel},
        xdg_wm_base::{self, XdgWmBase},
    },
    xdg_output::zv1::server::{
        zxdg_output_manager_v1::{self, ZxdgOutputManagerV1},
        zxdg_output_v1::ZxdgOutputV1,
    },
};
use wayland_server::backend::{ClientData, ClientId, GlobalId};
use wayland_server::protocol::{
    wl_buffer::WlBuffer,
    wl_callback::WlCallback,
    wl_compositor::{self, WlCompositor},
    wl_output::{self, WlOutput},
    wl_region::{self, WlRegion},
    wl_shm::{self, WlShm},
    wl_shm_pool::{self, WlShmPool},
    wl_surface::{self, WlSurface},
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New, Resource, WEnum,
};

use super::desk::Desk;
use super::devices::Devices;
use super::hyprland::Hyprland;
use super::others::Others;
use super::shell::{Layer, Popup};
use super::shots::{Sheet, Shots};

/// The layouts the GPU here takes, for the server to offer.
pub const MODIFIERS: &str = "DUX_WAYLAND_MODIFIERS";

const LINEAR: u64 = 0;
const AS_THE_DRIVER_LIKES: u64 = 0x00ff_ffff_ffff_ffff;

fn modifiers() -> BTreeSet<u64> {
    let of_the_driver = std::env::var(MODIFIERS).unwrap_or_default();
    of_the_driver.split(',').filter_map(|m| m.parse().ok()).chain([LINEAR, AS_THE_DRIVER_LIKES]).collect()
}

/// What a case wants of the compositor.
#[derive(Clone, Copy)]
pub struct Options {
    pub decorations: bool,
    pub fractional: bool,
    pub preferred_scale: u32,
    pub no_viewport: bool,
    pub seat: bool,
    /// The newer way to take pictures, next to the older.
    pub sessions: bool,
    /// Draws at the first commit after a refresh, and leaves later ones for the next, as a nested niri does.
    pub eager: bool,
    /// Drops the first picture of each surface, as gamescope can.
    pub drops_first: bool,
    /// Has Hyprland's own protocols.
    pub hyprland: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            decorations: true,
            fractional: true,
            preferred_scale: 180,
            no_viewport: false,
            seat: true,
            sessions: true,
            eager: false,
            drops_first: false,
            hyprland: false,
        }
    }
}

#[derive(Default)]
pub struct Surface {
    pub wl: Option<WlSurface>,
    pub shell: Option<XdgSurface>,
    pub top: Option<XdgToplevel>,
    pub popup: Option<Popup>,
    pub layer: Option<Layer>,
    pub lock: Option<ExtSessionLockSurfaceV1>,
    /// What a lock's surface was asked to be, by the serial of that.
    pub sizes: BTreeMap<u32, (i32, i32)>,
    pub blur: Option<Vec<[i32; 4]>>,
    /// The tokens it was to come forward with.
    pub tokens: Vec<String>,
    pub title: String,
    pub app_id: String,
    pub min: (i32, i32),
    pub max: (i32, i32),
    pub geometry: (i32, i32),
    pub viewport: (i32, i32),
    pub input: Option<Vec<[i32; 4]>>,
    pub input_requests: u32,
    pub opaque: bool,
    pub opaque_requests: u32,
    pub decoration: Option<Mode>,
    frame: Option<ZxdgToplevelDecorationV1>,
    /// The size of the attached buffer.
    pub buffer: Option<(i32, i32)>,
    pub commits: u32,
    /// Those with a new buffer.
    pub frames: u32,
    pub frame_requests: u32,
    pub presentations: u32,
    pub acked: u32,
    pub ack_at_commit: u32,
    pub xdg_acks: u32,
    pub wishes: Vec<&'static str>,
    /// What a press was used for: its serial and a detail.
    pub grabs: Vec<(&'static str, u32, u32)>,
    attached: Option<Option<WlBuffer>>,
    pub shown: Option<WlBuffer>,
    callbacks: Vec<WlCallback>,
    feedback: Vec<WpPresentationFeedback>,
    /// Those of the frame that is on its way to the screen.
    drawn: (Vec<WlCallback>, Vec<WpPresentationFeedback>),
    pub configured: bool,
    /// The last picture was dropped.
    pub dropped: bool,
}

impl Surface {
    fn draw(&mut self) -> bool {
        if self.dropped {
            return false;
        }
        self.drawn.0.append(&mut self.callbacks);
        self.drawn.1.append(&mut self.feedback);
        !self.drawn.0.is_empty()
    }

    fn has_role(&self) -> bool {
        self.shell.is_some() || self.layer.is_some() || self.lock.is_some()
    }
}

pub struct Server {
    pub preferred_scale: u32,
    pub buffers: Vec<(i32, i32)>,
    pub retired_frames: u32,
    pub handle: DisplayHandle,
    pub surfaces: BTreeMap<u32, Surface>,
    pub regions: BTreeMap<u32, Vec<[i32; 4]>>,
    pub outputs: BTreeMap<&'static str, (GlobalId, Vec<WlOutput>)>,
    /// Whether anyone can see the windows: without that no frame is asked for.
    pub visible: bool,
    pub covered: Option<&'static str>,
    /// The sizes of the buffers that share the GPU's memory.
    pub gpu_buffers: Vec<(i32, i32)>,
    /// The numbers of the frame callbacks that went with their surface.
    pub dropped: BTreeSet<u32>,
    /// One of those is the number of something else now.
    pub given_again: bool,
    pub serial: u32,
    pub errors: BTreeSet<String>,
    pub devices: Devices,
    pub desk: Desk,
    pub shots: Shots,
    pub others: Others,
    pub hyprland: Hyprland,
    clients: Vec<(ClientId, UnixStream)>,
    refresh: Instant,
    pub refreshes: u32,
    pub shm_binds: u32,
    eager: bool,
    drops_first: bool,
    pub hold_configure: bool,
    drawing: bool,
    asleep: bool,
    /// The buffers it doesn't give back, while it doesn't.
    kept: Option<Vec<WlBuffer>>,
}

#[derive(Clone)]
pub struct Shared(Arc<Mutex<Server>>);

impl Shared {
    /// Listens on `name` until the process ends.
    pub fn start(name: &str, options: Options) -> Self {
        let display = Display::<Server>::new().expect("a display");
        let handle = display.handle();
        let h = &handle;
        h.create_global::<Server, WlCompositor, _>(6, ());
        h.create_global::<Server, WlShm, _>(1, ());
        h.create_global::<Server, ZwpLinuxDmabufV1, _>(3, ());
        h.create_global::<Server, XdgWmBase, _>(6, ());
        h.create_global::<Server, ZxdgOutputManagerV1, _>(3, ());
        if !options.no_viewport {
            h.create_global::<Server, WpViewporter, _>(1, ());
        }
        h.create_global::<Server, WpPresentation, _>(1, ());
        super::shell::globals(h);
        super::desk::globals(h);
        super::others::globals(h);
        super::shots::globals(h, options.sessions);
        let seat = options.seat.then(|| super::devices::globals(h));
        if options.decorations {
            h.create_global::<Server, ZxdgDecorationManagerV1, _>(1, ());
        }
        if options.hyprland {
            super::hyprland::globals(h);
        }
        if options.fractional {
            h.create_global::<Server, WpFractionalScaleManagerV1, _>(1, ());
        }
        let mut server = Server {
            preferred_scale: options.preferred_scale,
            buffers: vec![],
            retired_frames: 0,
            handle,
            surfaces: BTreeMap::new(),
            regions: BTreeMap::new(),
            outputs: BTreeMap::new(),
            visible: true,
            covered: None,
            gpu_buffers: Vec::new(),
            dropped: BTreeSet::new(),
            given_again: false,
            serial: 1,
            errors: BTreeSet::new(),
            devices: Devices::default(),
            desk: Desk::default(),
            shots: Shots::default(),
            others: Others::default(),
            hyprland: Hyprland::default(),
            clients: Vec::new(),
            refresh: Instant::now(),
            refreshes: 0,
            shm_binds: 0,
            eager: options.eager,
            drops_first: options.drops_first,
            hold_configure: false,
            drawing: false,
            asleep: false,
            kept: None,
        };
        server.plug("one");
        server.devices.global = seat;
        let shared = Arc::new(Mutex::new(server));
        let socket = ListeningSocket::bind(name).expect("a socket");
        let state = shared.clone();
        std::thread::spawn(move || serve(display, &socket, &state));
        Self(shared)
    }

    pub fn get(&self) -> MutexGuard<'_, Server> {
        self.0.lock().unwrap()
    }
}

fn serve(mut display: Display<Server>, socket: &ListeningSocket, state: &Mutex<Server>) -> ! {
    loop {
        if state.lock().unwrap().asleep {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        if let Some(stream) = socket.accept().expect("a client") {
            let socket = stream.try_clone().expect("a second handle");
            let client = display.handle().insert_client(stream, Arc::new(Nobody)).expect("room for a client");
            state.lock().unwrap().clients.push((client.id(), socket));
        }
        {
            let mut server = state.lock().unwrap();
            display.dispatch_clients(&mut server).expect("requests");
            server.tick();
            display.flush_clients().expect("a flush");
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

struct Nobody;

impl ClientData for Nobody {}

impl Server {
    /// `kill_client` closes nothing before the client's next request.
    pub fn cut(&self, wl: &WlSurface) {
        let client = wl.client().expect("a client").id();
        let (_, socket) = self.clients.iter().find(|c| c.0 == client).expect("its socket");
        socket.shutdown(Shutdown::Both).expect("a cut");
    }

    /// Hangs from now on, or goes on.
    pub fn sleep(&mut self, on: bool) {
        self.asleep = on;
    }

    /// Whether to keep the buffers that are no longer shown.
    pub fn keep(&mut self, on: bool) {
        let kept = std::mem::replace(&mut self.kept, on.then(Vec::new));
        kept.into_iter().flatten().for_each(|b| b.release());
    }

    pub fn plug(&mut self, name: &'static str) {
        let id = self.handle.create_global::<Server, WlOutput, _>(4, name);
        self.outputs.insert(name, (id, Vec::new()));
    }

    pub fn unplug(&mut self, name: &str) {
        let (id, _) = self.outputs.remove(name).expect("an output");
        self.handle.remove_global::<Server>(id);
    }

    /// The only window, or the newest.
    pub fn window(&self) -> Option<&Surface> {
        self.surfaces.values().rev().find(|s| s.shell.is_some())
    }

    pub fn named(&self, title: &str) -> Option<&Surface> {
        self.surfaces.values().find(|s| s.title == title)
    }

    pub fn surface(&mut self, wl: &WlSurface) -> &mut Surface {
        self.surfaces.entry(wl.id().protocol_id()).or_default()
    }

    pub fn configure(&mut self, title: &str, size: (i32, i32), states: &[xdg_toplevel::State]) -> u32 {
        self.serial += 1;
        let s = self.surfaces.values().find(|s| s.title == title && s.top.is_some()).expect("a window");
        let states = states.iter().flat_map(|s| (*s as u32).to_ne_bytes()).collect();
        s.top.as_ref().unwrap().configure(size.0, size.1, states);
        s.shell.as_ref().unwrap().configure(self.serial);
        self.serial
    }

    pub fn refuse_frames(&self, title: &str) {
        let s = self.surfaces.values().find(|s| s.title == title).expect("a window");
        s.frame.as_ref().expect("a wish").configure(Mode::ClientSide);
    }

    pub fn enter(&self, title: &str, output: &str) {
        let s = self.surfaces.values().find(|s| s.title == title).expect("a window");
        self.outputs[output].1.iter().for_each(|o| s.wl.as_ref().unwrap().enter(o));
    }

    pub fn leave(&self, title: &str, output: &str) {
        let s = self.surfaces.values().find(|s| s.title == title).expect("a window");
        self.outputs[output].1.iter().for_each(|o| s.wl.as_ref().unwrap().leave(o));
    }

    /// Asks for frames at 100 Hz.
    fn tick(&mut self) {
        if self.refresh.elapsed() < Duration::from_millis(10) || !self.visible {
            return;
        }
        self.refresh = Instant::now();
        self.refreshes += 1;
        let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
        let ms = (now.tv_sec * 1000 + now.tv_nsec / 1_000_000) as u32;
        self.drawing = false;
        for s in self.surfaces.values_mut() {
            if self.covered == Some(s.title.as_str()) {
                continue;
            }
            if !self.eager {
                s.draw();
            }
            s.drawn.0.drain(..).for_each(|c| c.done(ms));
            for f in s.drawn.1.drain(..) {
                s.presentations += 1;
                f.presented(
                    (now.tv_sec >> 32) as u32,
                    now.tv_sec as u32,
                    now.tv_nsec as u32,
                    10_000_000,
                    0,
                    0,
                    wp_presentation_feedback::Kind::Vsync,
                );
            }
            if self.eager {
                self.drawing |= s.draw();
            }
        }
    }

    fn commit(&mut self, wl: &WlSurface) {
        self.serial += 1;
        let serial = self.serial;
        let drops_first = self.drops_first;
        let s = self.surface(wl);
        s.commits += 1;
        s.ack_at_commit = s.acked;
        s.dropped = drops_first && s.frames == 0 && matches!(s.attached, Some(Some(_)));
        if s.dropped {
            s.feedback.drain(..).for_each(|f| f.discarded());
        }
        let empty = s.lock.is_some() && s.shown.is_none() && !matches!(s.attached, Some(Some(_)));
        if empty {
            self.errors.insert("an empty commit of a lock's surface".into());
            return;
        }
        // As wlroots has it.
        let other = s.lock.is_some() && s.acked != 0 && s.sizes.get(&s.acked) != Some(&s.viewport);
        if let Some(buffer) = s.attached.take() {
            let early = buffer.is_some() && s.has_role() && s.acked == 0;
            s.buffer = buffer.as_ref().and_then(|b| b.data::<Sheet>().map(|s| s.size));
            s.frames += u32::from(buffer.is_some());
            if let Some(old) = std::mem::replace(&mut s.shown, buffer) {
                match &mut self.kept {
                    Some(kept) => kept.push(old),
                    None => old.release(),
                }
            }
            if early {
                self.errors.insert("a buffer before the first configure".into());
            }
        }
        if other {
            self.errors.insert("a lock's surface of another size than it agreed to".into());
        }
        self.commit_shell(wl);
        if self.eager && !self.drawing {
            self.drawing = self.surface(wl).draw();
        }
        if self.hold_configure {
            return;
        }
        let s = self.surface(wl);
        if let (Some(shell), Some(top), false) = (&s.shell, &s.top, s.configured) {
            top.configure(0, 0, Vec::new());
            shell.configure(serial);
            s.configured = true;
        }
    }
}

/// Requests with nothing to keep.
macro_rules! nothing {
    ($($kind:ty, $data:ty;)*) => {$(
        impl Dispatch<$kind, $data> for Server {
            fn request(
                _: &mut Self, _: &Client, _: &$kind, _: <$kind as Resource>::Request, _: &$data, _: &DisplayHandle,
                _: &mut DataInit<'_, Self>,
            ) {
            }
        }
    )*};
}

/// Globals that say nothing when bound.
macro_rules! global {
    ($($kind:ty),*) => {$(
        impl GlobalDispatch<$kind, ()> for Server {
            fn bind(
                _: &mut Self, _: &DisplayHandle, _: &Client, new: New<$kind>, _: &(), init: &mut DataInit<'_, Self>,
            ) {
                init.init(new, ());
            }
        }
    )*};
}

/// Requests of one object, with the server, the object, the request, its data and the maker of new ones.
macro_rules! requests {
    ($($kind:ty, $data:ty, $request:ty, |$s:ident, $o:ident, $r:ident, $d:ident, $init:ident| $body:expr;)*) => {$(
        impl Dispatch<$kind, $data> for Server {
            fn request(
                $s: &mut Self, _: &Client, $o: &$kind, $r: $request, $d: &$data, _: &DisplayHandle,
                $init: &mut DataInit<'_, Self>,
            ) {
                $body
            }
        }
    )*};
}

pub(crate) use {global, nothing, requests};

global!(WlCompositor, XdgWmBase, ZxdgOutputManagerV1, WpViewporter, ZxdgDecorationManagerV1);
global!(WpFractionalScaleManagerV1);
nothing! {
    WlCallback, ();
    WlBuffer, Sheet;
    WlOutput, ();
    ZxdgOutputV1, ();
    WpFractionalScaleV1, ();
    WpPresentationFeedback, ();
}

impl Dispatch<WlCompositor, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &WlCompositor,
        r: wl_compositor::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match r {
            wl_compositor::Request::CreateSurface { id } => {
                let wl = init.init(id, ());
                s.given_again |= s.dropped.contains(&wl.id().protocol_id());
                // Ids are used again.
                s.surfaces.insert(wl.id().protocol_id(), Surface { wl: Some(wl), ..Surface::default() });
            }
            wl_compositor::Request::CreateRegion { id } => {
                let region = init.init(id, ());
                s.regions.insert(region.id().protocol_id(), Vec::new());
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegion, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        region: &WlRegion,
        r: wl_region::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let wl_region::Request::Add { x, y, width, height } = r {
            s.regions.entry(region.id().protocol_id()).or_default().push([x, y, width, height]);
        }
    }
}

impl Dispatch<WlSurface, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        wl: &WlSurface,
        r: wl_surface::Request,
        _: &(),
        display: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use wl_surface::Request as R;
        match r {
            R::Attach { buffer, .. } => s.surface(wl).attached = Some(buffer),
            R::Frame { callback } => {
                let c = init.init(callback, ());
                s.given_again |= s.dropped.contains(&c.id().protocol_id());
                s.surface(wl).callbacks.push(c);
                s.surface(wl).frame_requests += 1;
            }
            R::SetInputRegion { region } => {
                s.surface(wl).input_requests += 1;
                let r = region.map(|r| s.regions[&r.id().protocol_id()].clone());
                s.surface(wl).input = r;
            }
            R::SetOpaqueRegion { region } => {
                let surface = s.surface(wl);
                surface.opaque_requests += 1;
                surface.opaque = region.is_some();
            }
            R::Commit => s.commit(wl),
            R::Destroy => {
                s.retired_frames += s.surface(wl).frames;
                if s.surface(wl).has_role() {
                    s.errors.insert("a surface destroyed before its role".into());
                }
                // As wlroots does.
                for c in s.surfaces.remove(&wl.id().protocol_id()).into_iter().flat_map(|gone| gone.callbacks) {
                    s.dropped.insert(c.id().protocol_id());
                    display.backend_handle().destroy_object::<Self>(&c.id()).unwrap();
                }
            }
            _ => {}
        }
    }
}

impl GlobalDispatch<WlShm, ()> for Server {
    fn bind(s: &mut Self, _: &DisplayHandle, _: &Client, new: New<WlShm>, _: &(), init: &mut DataInit<'_, Self>) {
        s.shm_binds += 1;
        let shm = init.init(new, ());
        shm.format(wl_shm::Format::Argb8888);
        shm.format(wl_shm::Format::Xrgb8888);
    }
}

impl Dispatch<WlShm, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlShm,
        r: wl_shm::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm::Request::CreatePool { id, fd, .. } = r {
            init.init(id, Arc::new(fd));
        }
    }
}

impl Dispatch<WlShmPool, Arc<OwnedFd>> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &WlShmPool,
        r: wl_shm_pool::Request,
        file: &Arc<OwnedFd>,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm_pool::Request::CreateBuffer { id, width, height, stride, .. } = r {
            s.buffers.push((width, height));
            init.init(id, Sheet { file: Some(file.clone()), size: (width, height), stride });
        }
    }
}

impl GlobalDispatch<ZwpLinuxDmabufV1, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ZwpLinuxDmabufV1>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        let dmabuf = init.init(new, ());
        // ARGB8888 and XRGB8888.
        for format in [0x3432_5241, 0x3432_5258] {
            dmabuf.format(format);
            for m in modifiers() {
                dmabuf.modifier(format, (m >> 32) as u32, m as u32);
            }
        }
    }
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpLinuxDmabufV1,
        r: zwp_linux_dmabuf_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let zwp_linux_dmabuf_v1::Request::CreateParams { params_id } = r {
            init.init(params_id, ());
        }
    }
}

impl Dispatch<ZwpLinuxBufferParamsV1, ()> for Server {
    fn request(
        s: &mut Self,
        client: &Client,
        params: &ZwpLinuxBufferParamsV1,
        r: zwp_linux_buffer_params_v1::Request,
        _: &(),
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use zwp_linux_buffer_params_v1::Request as R;
        match r {
            R::CreateImmed { buffer_id, width, height, .. } => {
                s.gpu_buffers.push((width, height));
                init.init(buffer_id, Sheet { file: None, size: (width, height), stride: width * 4 });
            }
            R::Create { .. } if s.shots.refuses => params.failed(),
            R::Create { width, height, .. } => {
                let sheet = Sheet { file: None, size: (width, height), stride: width * 4 };
                let b = client.create_resource::<WlBuffer, _, Self>(dh, 1, sheet).expect("a buffer");
                match &mut s.shots.held {
                    Some(held) => held.push((params.clone(), b)),
                    None => params.created(&b),
                }
            }
            _ => {}
        }
    }
}

impl GlobalDispatch<WlOutput, &'static str> for Server {
    fn bind(
        s: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WlOutput>,
        name: &&'static str,
        init: &mut DataInit<'_, Self>,
    ) {
        let o = init.init(new, ());
        o.geometry(
            0,
            0,
            600,
            340,
            wl_output::Subpixel::Unknown,
            "Dux".into(),
            "T1".into(),
            wl_output::Transform::Normal,
        );
        o.mode(wl_output::Mode::Current, 3000, 1500, 100_000);
        o.scale(2);
        o.name((*name).into());
        o.done();
        if let Some(known) = s.outputs.get_mut(name) {
            known.1.push(o);
        }
    }
}

impl Dispatch<ZxdgOutputManagerV1, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &ZxdgOutputManagerV1,
        r: zxdg_output_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let zxdg_output_manager_v1::Request::GetXdgOutput { id, output } = r {
            let x = init.init(id, ());
            let second = s.outputs.get("two").is_some_and(|(_, bound)| bound.contains(&output));
            x.logical_position(if second { 2010 } else { 10 }, 20);
            x.logical_size(2000, 1000);
            output.done();
        }
    }
}

impl Dispatch<WpViewporter, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpViewporter,
        r: wp_viewporter::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let wp_viewporter::Request::GetViewport { id, surface } = r {
            init.init(id, surface);
        }
    }
}

impl Dispatch<WpViewport, WlSurface> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &WpViewport,
        r: wp_viewport::Request,
        surface: &WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let wp_viewport::Request::SetDestination { width, height } = r {
            s.surface(surface).viewport = (width, height);
        }
    }
}

impl Dispatch<WpFractionalScaleManagerV1, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &WpFractionalScaleManagerV1,
        r: wp_fractional_scale_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let wp_fractional_scale_manager_v1::Request::GetFractionalScale { id, .. } = r {
            init.init(id, ()).preferred_scale(s.preferred_scale);
        }
    }
}

impl GlobalDispatch<WpPresentation, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WpPresentation>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(new, ()).clock_id(rustix::time::ClockId::Monotonic as u32);
    }
}

impl Dispatch<WpPresentation, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &WpPresentation,
        r: wp_presentation::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let wp_presentation::Request::Feedback { surface, callback } = r {
            let f = init.init(callback, ());
            s.surface(&surface).feedback.push(f);
        }
    }
}

impl Dispatch<ZxdgDecorationManagerV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZxdgDecorationManagerV1,
        r: zxdg_decoration_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let zxdg_decoration_manager_v1::Request::GetToplevelDecoration { id, toplevel } = r {
            let surface = toplevel.data::<WlSurface>().expect("a surface").clone();
            init.init(id, surface);
        }
    }
}

impl Dispatch<ZxdgToplevelDecorationV1, WlSurface> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        d: &ZxdgToplevelDecorationV1,
        r: zxdg_toplevel_decoration_v1::Request,
        surface: &WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zxdg_toplevel_decoration_v1::Request::SetMode { mode: WEnum::Value(mode) } = r {
            let it = s.surface(surface);
            (it.decoration, it.frame) = (Some(mode), Some(d.clone()));
            d.configure(mode);
        }
    }
}

impl Dispatch<XdgWmBase, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &XdgWmBase,
        r: xdg_wm_base::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match r {
            xdg_wm_base::Request::GetXdgSurface { id, surface } => {
                let shell = init.init(id, surface.clone());
                s.given_again |= s.dropped.contains(&shell.id().protocol_id());
                s.surface(&surface).shell = Some(shell);
            }
            xdg_wm_base::Request::CreatePositioner { id } => {
                init.init(id, Mutex::default());
            }
            _ => {}
        }
    }
}

impl Dispatch<XdgSurface, WlSurface> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &XdgSurface,
        r: xdg_surface::Request,
        wl: &WlSurface,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use xdg_surface::Request as R;
        match r {
            R::GetToplevel { id } => {
                let top = init.init(id, wl.clone());
                s.surface(wl).top = Some(top);
            }
            R::GetPopup { id, parent, positioner } => {
                let popup = init.init(id, wl.clone());
                s.add_popup(wl, popup, parent.and_then(|p| p.data::<WlSurface>().cloned()), &positioner);
            }
            R::SetWindowGeometry { width, height, .. } => s.surface(wl).geometry = (width, height),
            R::AckConfigure { serial } => {
                let surface = s.surface(wl);
                surface.acked = serial;
                surface.xdg_acks += 1;
            }
            R::Destroy => {
                if s.surface(wl).top.is_some() || s.surface(wl).popup.is_some() {
                    s.errors.insert("an xdg_surface destroyed before its role".into());
                }
                let surface = s.surface(wl);
                surface.shell = None;
                surface.acked = 0;
                surface.configured = false;
            }
            _ => {}
        }
    }
}

impl Dispatch<XdgToplevel, WlSurface> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &XdgToplevel,
        r: xdg_toplevel::Request,
        wl: &WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use xdg_toplevel::Request as R;
        if let R::SetParent { parent: Some(parent) } = &r {
            // A compositor can ignore a parent that has not committed a buffer.
            if s.surface(parent.data::<WlSurface>().unwrap()).frames > 0 {
                s.surface(wl).wishes.push("parent");
            }
        }
        let s = s.surface(wl);
        match r {
            R::SetTitle { title } => s.title = title,
            R::SetAppId { app_id } => s.app_id = app_id,
            R::SetMinSize { width, height } => s.min = (width, height),
            R::SetMaxSize { width, height } => s.max = (width, height),
            R::SetMaximized => s.wishes.push("maximized"),
            R::UnsetMaximized => s.wishes.push("not maximized"),
            R::SetFullscreen { .. } => s.wishes.push("fullscreen"),
            R::UnsetFullscreen => s.wishes.push("not fullscreen"),
            R::SetMinimized => s.wishes.push("minimized"),
            R::Move { serial, .. } => s.grabs.push(("move", serial, 0)),
            R::Resize { serial, edges: WEnum::Value(e), .. } => s.grabs.push(("resize", serial, e as u32)),
            R::ShowWindowMenu { serial, .. } => s.grabs.push(("menu", serial, 0)),
            R::Destroy => s.top = None,
            _ => {}
        }
    }
}
