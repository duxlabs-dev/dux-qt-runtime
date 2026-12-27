// SPDX-License-Identifier: LGPL-3.0-only
//! A private clipboard for a daemon whose data control protocol predates
//! support in the host compositor. Acknowledge only after the pipe was readied.
use std::io::{BufRead, Write};
use std::sync::Arc;
use std::time::Duration;
use wayland_protocols::ext::data_control::v1::server::{
    ext_data_control_device_v1::{self as device, ExtDataControlDeviceV1 as Device},
    ext_data_control_manager_v1::{self as manager, ExtDataControlManagerV1 as Manager},
    ext_data_control_offer_v1::{self as offer, ExtDataControlOfferV1 as Offer},
    ext_data_control_source_v1::{self as source, ExtDataControlSourceV1 as Source},
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New, Resource,
    backend::ClientData,
    protocol::wl_seat::{self, Capability, WlSeat},
};
#[derive(Default)]
struct Host {
    target: Option<Device>,
    pending: Option<String>,
}
struct Guest;
impl ClientData for Guest {}
impl GlobalDispatch<WlSeat, ()> for Host {
    fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, new: New<WlSeat>, _: &(), init: &mut DataInit<'_, Self>) {
        let seat = init.init(new, ());
        seat.capabilities(Capability::empty());
        if seat.version() >= 2 {
            seat.name("seat0".into())
        }
    }
}
impl GlobalDispatch<Manager, ()> for Host {
    fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, new: New<Manager>, _: &(), init: &mut DataInit<'_, Self>) {
        init.init(new, ());
    }
}
macro_rules! ignore {
    ($ty:ty,$req:ty) => {
        impl Dispatch<$ty, ()> for Host {
            fn request(
                _: &mut Self,
                _: &Client,
                _: &$ty,
                _: $req,
                _: &(),
                _: &DisplayHandle,
                _: &mut DataInit<'_, Self>,
            ) {
            }
        }
    };
}
ignore!(WlSeat, wl_seat::Request);
ignore!(Device, device::Request);
ignore!(Source, source::Request);
impl Dispatch<Manager, ()> for Host {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &Manager,
        req: manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match req {
            manager::Request::GetDataDevice { id, .. } => {
                let d = init.init(id, ());
                d.selection(None);
                d.primary_selection(None);
                state.target = Some(d);
            }
            manager::Request::CreateDataSource { id } => {
                init.init(id, ());
            }
            _ => (),
        }
    }
}
impl Dispatch<Offer, String> for Host {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &Offer,
        req: offer::Request,
        data: &String,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let offer::Request::Receive { fd, .. } = req {
            std::fs::File::from(fd).write_all(data.as_bytes()).expect("receiver");
            if state.pending.as_ref() == Some(data) {
                state.pending = None;
                println!("sent {data}");
            }
        }
    }
}
fn main() {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap();
    assert!(dir.starts_with(&(std::env::var("WALK").unwrap() + "/runs/")) && dir.ends_with("/run"));
    let socket = ListeningSocket::bind_absolute(std::path::Path::new(&dir).join("selection")).unwrap();
    let mut display: Display<Host> = Display::new().unwrap();
    let mut h = display.handle();
    h.create_global::<Host, WlSeat, ()>(7, ());
    h.create_global::<Host, Manager, ()>(1, ());
    let mut host = Host::default();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            tx.send(line.unwrap()).unwrap();
        }
    });
    loop {
        if let Some(s) = socket.accept().unwrap() {
            h.insert_client(s, Arc::new(Guest)).unwrap();
        }
        display.dispatch_clients(&mut host).unwrap();
        match rx.recv_timeout(Duration::from_millis(3)) {
            Ok(data) => {
                let d = host.target.as_ref().expect("daemon not connected");
                let item = d.client().unwrap().create_resource::<Offer, _, Host>(&h, 1, data.clone()).unwrap();
                d.data_offer(&item);
                item.offer("text/plain;charset=utf-8".into());
                item.offer("text/plain".into());
                d.selection(Some(&item));
                host.pending = Some(data);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => (),
        }
        display.flush_clients().unwrap();
    }
}
