// SPDX-License-Identifier: LGPL-3.0-only
//! A private focus target, opaque cover or looping 24 fps video test card.
use std::{
    fs::File,
    os::fd::AsFd,
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_registry,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel::XdgToplevel, xdg_wm_base};
struct State(bool);
delegate_noop!(State: ignore WlCompositor);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlShmPool);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore XdgToplevel);
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        w: &xdg_wm_base::XdgWmBase,
        e: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            w.pong(serial);
        }
    }
}
impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        s: &mut Self,
        w: &xdg_surface::XdgSurface,
        e: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = e {
            w.ack_configure(serial);
            s.0 = true;
        }
    }
}
fn main() {
    let root = std::env::var("WALK_DIR").unwrap() + "/runs/";
    assert!(std::env::var("WAYLAND_DISPLAY").unwrap().starts_with(&root));
    assert!(std::env::current_dir().unwrap().starts_with(&root));
    let video = std::env::args().nth(1).as_deref() == Some("video");
    let (w, h, n) = if video { (640, 360, 24) } else { (1920, 1200, 1) };
    let bytes = w * h * 4;
    let file = if video {
        assert!(
            std::process::Command::new("gst-launch-1.0")
                .args([
                    "-q",
                    "videotestsrc",
                    "num-buffers=24",
                    "pattern=ball",
                    "!",
                    "video/x-raw,format=BGRx,width=640,height=360,framerate=24/1",
                    "!",
                    "filesink",
                    "location=clip.raw"
                ])
                .status()
                .unwrap()
                .success()
        );
        File::options().read(true).write(true).open("clip.raw").unwrap()
    } else {
        let f = File::create_new("cover.raw").unwrap();
        f.set_len(bytes as u64).unwrap();
        f
    };
    assert_eq!(file.metadata().unwrap().len(), (bytes * n) as u64);
    let conn = Connection::connect_to_env().unwrap();
    let (g, mut q) = registry_queue_init::<State>(&conn).unwrap();
    let hdl = q.handle();
    let mut state = State(false);
    let comp: WlCompositor = g.bind(&hdl, 4..=4, ()).unwrap();
    let wm: xdg_wm_base::XdgWmBase = g.bind(&hdl, 1..=1, ()).unwrap();
    let shm: WlShm = g.bind(&hdl, 1..=1, ()).unwrap();
    let surface = comp.create_surface(&hdl, ());
    let shell = wm.get_xdg_surface(&surface, &hdl, ());
    let top = shell.get_toplevel(&hdl, ());
    top.set_app_id("walkscreen".into());
    surface.commit();
    while !state.0 {
        q.blocking_dispatch(&mut state).unwrap();
    }
    let pool = shm.create_pool(file.as_fd(), bytes * n, &hdl, ());
    // Immutable frames are safe to reattach even before release.
    let frames: Vec<_> =
        (0..n).map(|i| pool.create_buffer(bytes * i, w, h, w * 4, Format::Xrgb8888, &hdl, ())).collect();
    pool.destroy();
    let start = Instant::now();
    for i in 0..24 * 300 {
        surface.attach(Some(&frames[i % frames.len()]), 0, 0);
        surface.damage_buffer(0, 0, w, h);
        surface.commit();
        q.roundtrip(&mut state).unwrap();
        if i == 0 {
            println!("mapped");
        }
        if !video {
            loop {
                q.blocking_dispatch(&mut state).unwrap();
            }
        }
        std::thread::sleep(
            (start + Duration::from_secs_f64((i + 1) as f64 / 24.)).saturating_duration_since(Instant::now()),
        );
    }
}
