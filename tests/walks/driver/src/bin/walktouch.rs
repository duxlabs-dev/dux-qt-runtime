//! A touch screen for the headless sway of a walk: `walktouch SOCKET` is a compositor whose only window is an output of
//! that sway, which passes on the fingers put on it. Reads one command a line and answers each with `ok`.
//! down ID X Y | move ID X Y ... | up ID ... | cancel, with places from 0 to 1. What is on one line happens at once.
use std::io::BufRead;
use std::sync::Arc;
use std::time::{Duration, Instant};

use wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1};
use wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1};
use wayland_protocols::xdg::shell::server::xdg_surface::{self, XdgSurface};
use wayland_protocols::xdg::shell::server::xdg_toplevel::{self, XdgToplevel};
use wayland_protocols::xdg::shell::server::xdg_wm_base::{self, XdgWmBase};
use wayland_server::backend::ClientData;
use wayland_server::protocol::wl_buffer::{self, WlBuffer};
use wayland_server::protocol::wl_callback::{self, WlCallback};
use wayland_server::protocol::wl_compositor::{self, WlCompositor};
use wayland_server::protocol::wl_region::{self, WlRegion};
use wayland_server::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_server::protocol::wl_shm::{self, Format, WlShm};
use wayland_server::protocol::wl_shm_pool::{self, WlShmPool};
use wayland_server::protocol::wl_surface::{self, WlSurface};
use wayland_server::protocol::wl_touch::{self, WlTouch};
use wayland_server::{Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New};

// The size wlroots gives a window of its own, by which it divides the places.
const WINDOW: (f64, f64) = (1280., 720.);
const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");

#[derive(Default)]
struct Host {
    surface: Option<WlSurface>,
    touch: Option<WlTouch>,
    serial: u32,
}

struct Guest;
impl ClientData for Guest {}

macro_rules! ignore {
    ($($proxy:ty: $request:ty),*) => {$(
        impl Dispatch<$proxy, ()> for Host {
            fn request(_: &mut Host, _: &Client, _: &$proxy, _: $request, _: &(), _: &DisplayHandle, _: &mut DataInit<'_, Host>) {}
        }
    )*};
}
ignore!(WlRegion: wl_region::Request, WlBuffer: wl_buffer::Request, WlTouch: wl_touch::Request,
    ZwpLinuxBufferParamsV1: zwp_linux_buffer_params_v1::Request, XdgToplevel: xdg_toplevel::Request, WlCallback: wl_callback::Request);

macro_rules! global {
    ($($proxy:ty $(, $told:expr)?;)*) => {$(
        impl GlobalDispatch<$proxy, ()> for Host {
            fn bind(_: &mut Host, _: &DisplayHandle, _: &Client, new: New<$proxy>, _: &(), init: &mut DataInit<'_, Host>) {
                let _bound = init.init(new, ());
                $(($told)(&_bound);)?
            }
        }
    )*};
}
global! {
    WlCompositor;
    XdgWmBase;
    WlShm, |shm: &WlShm| [Format::Argb8888, Format::Xrgb8888].into_iter().for_each(|f| shm.format(f));
    // Nothing of it is ever used, but without it sway draws all its outputs in software.
    ZwpLinuxDmabufV1, |dmabuf: &ZwpLinuxDmabufV1| dmabuf.modifier(XRGB8888, 0, 0);
    WlSeat, |seat: &WlSeat| seat.capabilities(Capability::Touch);
}

impl Dispatch<WlCompositor, ()> for Host {
    fn request(host: &mut Host, _: &Client, _: &WlCompositor, request: wl_compositor::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Host>) {
        match request {
            wl_compositor::Request::CreateSurface { id } => {
                let surface = init.init(id, ());
                host.surface.get_or_insert(surface);
            }
            wl_compositor::Request::CreateRegion { id } => _ = init.init(id, ()),
            _ => {}
        }
    }
}

impl Dispatch<WlSurface, ()> for Host {
    fn request(_: &mut Host, _: &Client, _: &WlSurface, request: wl_surface::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Host>) {
        match request {
            wl_surface::Request::Frame { callback } => init.init(callback, ()).done(0),
            wl_surface::Request::Attach { buffer: Some(buffer), .. } => buffer.release(),
            _ => {}
        }
    }
}

impl Dispatch<WlShm, ()> for Host {
    fn request(_: &mut Host, _: &Client, _: &WlShm, request: wl_shm::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Host>) {
        if let wl_shm::Request::CreatePool { id, .. } = request {
            init.init(id, ());
        }
    }
}

impl Dispatch<WlShmPool, ()> for Host {
    fn request(_: &mut Host, _: &Client, _: &WlShmPool, request: wl_shm_pool::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Host>) {
        if let wl_shm_pool::Request::CreateBuffer { id, .. } = request {
            init.init(id, ());
        }
    }
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for Host {
    fn request(_: &mut Host, _: &Client, _: &ZwpLinuxDmabufV1, request: zwp_linux_dmabuf_v1::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Host>) {
        if let zwp_linux_dmabuf_v1::Request::CreateParams { params_id } = request {
            init.init(params_id, ());
        }
    }
}

impl Dispatch<XdgWmBase, ()> for Host {
    fn request(_: &mut Host, _: &Client, _: &XdgWmBase, request: xdg_wm_base::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Host>) {
        if let xdg_wm_base::Request::GetXdgSurface { id, .. } = request {
            init.init(id, ());
        }
    }
}

impl Dispatch<XdgSurface, ()> for Host {
    fn request(host: &mut Host, _: &Client, surface: &XdgSurface, request: xdg_surface::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Host>) {
        if let xdg_surface::Request::GetToplevel { id } = request {
            init.init(id, ()).configure(0, 0, Vec::new());
            host.serial += 1;
            surface.configure(host.serial);
        }
    }
}

impl Dispatch<WlSeat, ()> for Host {
    fn request(host: &mut Host, _: &Client, _: &WlSeat, request: wl_seat::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Host>) {
        if let wl_seat::Request::GetTouch { id } = request {
            host.touch = Some(init.init(id, ()));
        }
    }
}

impl Host {
    fn play(&mut self, line: &str, time: u32) {
        let (Some(surface), Some(touch)) = (&self.surface, &self.touch) else { panic!("no sway yet") };
        let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
        let numbers: Vec<f64> = rest.split(' ').filter(|w| !w.is_empty()).map(|w| w.parse().expect("a number")).collect();
        self.serial += 1;
        match what {
            "down" => {
                for p in numbers.as_chunks::<3>().0 {
                    touch.down(self.serial, time, surface, p[0] as i32, p[1] * WINDOW.0, p[2] * WINDOW.1);
                }
            }
            "move" => {
                for p in numbers.as_chunks::<3>().0 {
                    touch.motion(time, p[0] as i32, p[1] * WINDOW.0, p[2] * WINDOW.1);
                }
            }
            "up" => numbers.iter().for_each(|id| touch.up(self.serial, time, *id as i32)),
            "cancel" => return touch.cancel(),
            other => panic!("unknown command {other}"),
        }
        touch.frame();
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("walktouch SOCKET");
    let walks = std::env::var("WALK_DIR").expect("WALK_DIR") + "/runs/";
    assert!(path.starts_with(&walks), "{path} is not in a walk");
    let socket = ListeningSocket::bind_absolute(path.into()).expect("socket");
    let mut display: Display<Host> = Display::new().expect("display");
    let mut handle = display.handle();
    handle.create_global::<Host, WlCompositor, ()>(5, ());
    handle.create_global::<Host, XdgWmBase, ()>(1, ());
    handle.create_global::<Host, WlShm, ()>(1, ());
    handle.create_global::<Host, ZwpLinuxDmabufV1, ()>(3, ());
    handle.create_global::<Host, WlSeat, ()>(5, ());
    let (send, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            send.send(line.expect("a line")).expect("the host");
        }
    });
    let (mut host, start) = (Host::default(), Instant::now());
    loop {
        if let Some(stream) = socket.accept().expect("accept") {
            handle.insert_client(stream, Arc::new(Guest)).expect("client");
        }
        display.dispatch_clients(&mut host).expect("dispatch");
        match lines.recv_timeout(Duration::from_millis(2)) {
            Ok(line) => {
                host.play(&line, start.elapsed().as_millis() as u32);
                display.flush_clients().expect("flush");
                println!("ok");
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => display.flush_clients().expect("flush"),
        }
    }
}
