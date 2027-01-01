//! The compositor's seat, clipboards and input method.

use std::collections::BTreeMap;
use std::os::fd::{AsFd, OwnedFd};

use wayland_protocols::wp::{
    cursor_shape::v1::server::{
        wp_cursor_shape_device_v1::{self, Shape, WpCursorShapeDeviceV1},
        wp_cursor_shape_manager_v1::{self, WpCursorShapeManagerV1},
    },
    pointer_gestures::zv1::server::{
        zwp_pointer_gesture_pinch_v1::ZwpPointerGesturePinchV1,
        zwp_pointer_gestures_v1::{self, ZwpPointerGesturesV1},
    },
    primary_selection::zv1::server::{
        zwp_primary_selection_device_manager_v1::{self, ZwpPrimarySelectionDeviceManagerV1},
        zwp_primary_selection_device_v1::{self, ZwpPrimarySelectionDeviceV1},
        zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1,
        zwp_primary_selection_source_v1::ZwpPrimarySelectionSourceV1,
    },
    text_input::zv3::server::{
        zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
        zwp_text_input_v3::{self, ContentPurpose, ZwpTextInputV3},
    },
};
use wayland_server::backend::GlobalId;
use wayland_server::protocol::{
    wl_data_device::{self, WlDataDevice},
    wl_data_device_manager::{self, DndAction, WlDataDeviceManager},
    wl_data_offer::{self, WlDataOffer},
    wl_data_source::{self, WlDataSource},
    wl_keyboard::{self, WlKeyboard},
    wl_pointer::{self, WlPointer},
    wl_seat::{self, Capability, WlSeat},
    wl_surface::WlSurface,
    wl_touch::WlTouch,
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum};

use super::server::{Server, global, nothing, requests};

/// Two layouts, with enough keys to tell what is made of them.
const KEYMAP: &str = r#"xkb_keymap {
xkb_keycodes { minimum = 8; maximum = 255;
  <ESC> = 9; <AC01> = 38; <AB03> = 54; <LFSH> = 50; <LCTL> = 37; <DEAD> = 48; <KPEN> = 104; <TAB> = 23; };
xkb_types { virtual_modifiers NumLock;
  type "ONE_LEVEL" { modifiers = none; map[none] = Level1; level_name[Level1] = "Any"; };
  type "TWO_LEVEL" { modifiers = Shift; map[Shift] = Level2; };
  type "ALPHABETIC" { modifiers = Shift+Lock; map[Shift] = Level2; map[Lock] = Level2; };
};
xkb_compat { };
xkb_symbols {
  key <ESC> { type = "ONE_LEVEL", symbols[Group1] = [Escape] };
  key <AC01> { type = "ALPHABETIC", symbols[Group1] = [a, A], symbols[Group2] = [Cyrillic_ef, Cyrillic_EF] };
  key <AB03> { type = "ALPHABETIC", symbols[Group1] = [c, C], symbols[Group2] = [Cyrillic_es, Cyrillic_ES] };
  key <LFSH> { type = "ONE_LEVEL", repeat = no, symbols[Group1] = [Shift_L] };
  key <LCTL> { type = "ONE_LEVEL", repeat = no, symbols[Group1] = [Control_L] };
  key <DEAD> { type = "ONE_LEVEL", symbols[Group1] = [dead_acute] };
  key <KPEN> { type = "ONE_LEVEL", symbols[Group1] = [KP_Enter] };
  key <TAB> { type = "TWO_LEVEL", symbols[Group1] = [Tab, ISO_Left_Tab] };
};
};"#;

#[derive(Default)]
pub struct Text {
    pub on: bool,
    pub around: (String, i32, i32),
    pub purpose: Option<ContentPurpose>,
    pub caret: [i32; 4],
    pub commits: u32,
}

pub struct Drag {
    pub source: Option<WlDataSource>,
    pub serial: u32,
    pub icon: Option<WlSurface>,
}

#[derive(Default)]
pub struct Devices {
    /// The seat's.
    pub global: Option<GlobalId>,
    pressed: u32,
    pub pointer: Option<WlPointer>,
    pub seat: Option<WlSeat>,
    pub keyboard: Option<WlKeyboard>,
    pub touch: Option<WlTouch>,
    pub pinch: Option<ZwpPointerGesturePinchV1>,
    /// The enter's serial and the shape, `None` for a hidden pointer.
    pub cursors: Vec<(u32, Option<Shape>)>,
    pub input: Option<ZwpTextInputV3>,
    pub text: Text,
    pub data: Option<WlDataDevice>,
    pub primary: Option<ZwpPrimarySelectionDeviceV1>,
    pub mimes: BTreeMap<u32, Vec<String>>,
    pub selection: Option<(WlDataSource, u32)>,
    pub primary_selection: Option<ZwpPrimarySelectionSourceV1>,
    pub drag: Option<Drag>,
    /// What the client answered to an offer.
    pub accepted: Option<Option<String>>,
    pub actions: Option<(DndAction, DndAction)>,
    pub finished: bool,
    /// Pipes that a program was given and never wrote to the end of.
    pub stalled: Vec<OwnedFd>,
}

/// Makes them, and tells which one the seat is.
pub fn globals(h: &DisplayHandle) -> GlobalId {
    let seat = h.create_global::<Server, WlSeat, _>(9, ());
    h.create_global::<Server, WpCursorShapeManagerV1, _>(1, ());
    h.create_global::<Server, ZwpPointerGesturesV1, _>(3, ());
    h.create_global::<Server, ZwpTextInputManagerV3, _>(1, ());
    h.create_global::<Server, WlDataDeviceManager, _>(3, ());
    h.create_global::<Server, ZwpPrimarySelectionDeviceManagerV1, _>(1, ());
    seat
}

impl Server {
    pub fn wl(&self, title: &str) -> WlSurface {
        let s = self.surfaces.values().find(|s| s.title == title).expect("a window");
        s.wl.clone().expect("its surface")
    }

    pub fn next(&mut self) -> u32 {
        self.serial += 1;
        self.serial
    }

    pub fn point(&mut self, title: &str, x: f64, y: f64) -> u32 {
        let serial = self.next();
        let p = self.devices.pointer.clone().expect("a pointer");
        p.enter(serial, &self.wl(title), x, y);
        p.frame();
        serial
    }

    pub fn motion(&self, time: u32, x: f64, y: f64) {
        let p = self.devices.pointer.as_ref().expect("a pointer");
        p.motion(time, x, y);
        p.frame();
    }

    pub fn serial_of_press(&self) -> u32 {
        self.devices.pressed
    }

    pub fn button(&mut self, time: u32, button: u32, down: bool) -> u32 {
        let serial = self.next();
        if down {
            self.devices.pressed = serial;
        }
        let p = self.devices.pointer.as_ref().expect("a pointer");
        let state = if down { wl_pointer::ButtonState::Pressed } else { wl_pointer::ButtonState::Released };
        p.button(serial, time, button, state);
        p.frame();
        serial
    }

    pub fn focus(&mut self, title: &str) {
        let serial = self.next();
        let k = self.devices.keyboard.clone().expect("a keyboard");
        k.enter(serial, &self.wl(title), Vec::new());
        k.modifiers(serial, 0, 0, 0, 0);
    }

    pub fn unfocus(&mut self, title: &str) {
        let serial = self.next();
        self.devices.keyboard.clone().expect("a keyboard").leave(serial, &self.wl(title));
    }

    /// Plugs the only keyboard in, or takes it away.
    pub fn plug_keyboard(&mut self, there: bool) {
        let rest = Capability::Pointer | Capability::Touch;
        let seat = self.devices.seat.as_ref().expect("a seat");
        seat.capabilities(if there { rest | Capability::Keyboard } else { rest });
        self.devices.keyboard = None;
    }

    /// Takes the pointer and the touchscreen away without a word of what was on them.
    pub fn unplug_all_but_the_keyboard(&mut self) {
        self.devices.seat.as_ref().expect("a seat").capabilities(Capability::Keyboard);
        (self.devices.pointer, self.devices.touch) = (None, None);
    }

    pub fn unplug_the_seat(&mut self) {
        self.handle.remove_global::<Self>(self.devices.global.take().expect("a seat"));
    }

    pub fn hold(&mut self, mods: u32, group: u32) {
        let serial = self.next();
        self.devices.keyboard.as_ref().expect("a keyboard").modifiers(serial, mods, 0, 0, group);
    }

    pub fn key(&mut self, time: u32, code: u32, down: bool) {
        let serial = self.next();
        let state = if down { wl_keyboard::KeyState::Pressed } else { wl_keyboard::KeyState::Released };
        self.devices.keyboard.as_ref().expect("a keyboard").key(serial, time, code, state);
    }

    /// An offer from another program.
    pub fn offer(&self, mimes: &[&str]) -> WlDataOffer {
        let d = self.devices.data.as_ref().expect("a data device");
        let client = d.client().expect("a client");
        let offer = client.create_resource::<WlDataOffer, _, Self>(&self.handle, d.version(), ()).expect("an offer");
        d.data_offer(&offer);
        mimes.iter().for_each(|m| offer.offer((*m).into()));
        offer
    }

    /// Asks the client for what it copied. The end of the pipe has it.
    pub fn paste(&self, mime: &str) -> OwnedFd {
        let (read, write) = rustix::pipe::pipe().expect("a pipe");
        self.devices.selection.as_ref().expect("a selection").0.send(mime.into(), write.as_fd());
        read
    }
}

global!(WpCursorShapeManagerV1, ZwpPointerGesturesV1, ZwpTextInputManagerV3, WlDataDeviceManager);
global!(ZwpPrimarySelectionDeviceManagerV1);
nothing! {
    WlKeyboard, ();
    WlTouch, ();
    ZwpPointerGesturePinchV1, ();
    ZwpPrimarySelectionOfferV1, ();
    ZwpPrimarySelectionSourceV1, ();
}

impl GlobalDispatch<WlSeat, ()> for Server {
    fn bind(s: &mut Self, _: &DisplayHandle, _: &Client, new: New<WlSeat>, _: &(), init: &mut DataInit<'_, Self>) {
        let seat = init.init(new, ());
        seat.capabilities(Capability::Pointer | Capability::Keyboard | Capability::Touch);
        seat.name("seat0".into());
        s.devices.seat = Some(seat);
    }
}

requests! {
    WlSeat, (), wl_seat::Request, |s, _o, r, _d, init| {
        match r {
            wl_seat::Request::GetPointer { id } => s.devices.pointer = Some(init.init(id, ())),
            wl_seat::Request::GetTouch { id } => s.devices.touch = Some(init.init(id, ())),
            wl_seat::Request::GetKeyboard { id } => {
                let k = init.init(id, ());
                let fd = rustix::fs::memfd_create("keymap", rustix::fs::MemfdFlags::CLOEXEC).expect("a file");
                rustix::io::pwrite(&fd, KEYMAP.as_bytes(), 0).expect("room");
                k.keymap(wl_keyboard::KeymapFormat::XkbV1, fd.as_fd(), KEYMAP.len() as u32);
                k.repeat_info(50, 100);
                s.devices.keyboard = Some(k);
            }
            _ => {}
        }
    };
    WlPointer, (), wl_pointer::Request, |s, _o, r, _d, _init| {
        if let wl_pointer::Request::SetCursor { serial, surface: None, .. } = r {
            s.devices.cursors.push((serial, None));
        }
    };
    WpCursorShapeManagerV1, (), wp_cursor_shape_manager_v1::Request, |_s, _o, r, _d, init| {
        if let wp_cursor_shape_manager_v1::Request::GetPointer { cursor_shape_device, .. } = r {
            init.init(cursor_shape_device, ());
        }
    };
    WpCursorShapeDeviceV1, (), wp_cursor_shape_device_v1::Request, |s, _o, r, _d, _init| {
        if let wp_cursor_shape_device_v1::Request::SetShape { serial, shape: WEnum::Value(shape) } = r {
            s.devices.cursors.push((serial, Some(shape)));
        }
    };
    ZwpPointerGesturesV1, (), zwp_pointer_gestures_v1::Request, |s, _o, r, _d, init| {
        if let zwp_pointer_gestures_v1::Request::GetPinchGesture { id, .. } = r {
            s.devices.pinch = Some(init.init(id, ()));
        }
    };
    ZwpTextInputManagerV3, (), zwp_text_input_manager_v3::Request, |s, _o, r, _d, init| {
        if let zwp_text_input_manager_v3::Request::GetTextInput { id, .. } = r {
            s.devices.input = Some(init.init(id, ()));
        }
    };
    ZwpTextInputV3, (), zwp_text_input_v3::Request, |s, _o, r, _d, _init| {
        use zwp_text_input_v3::Request as R;
        let t = &mut s.devices.text;
        match r {
            R::Enable => t.on = true,
            R::Disable => t.on = false,
            R::SetSurroundingText { text, cursor, anchor } => t.around = (text, cursor, anchor),
            R::SetContentType { purpose: WEnum::Value(p), .. } => t.purpose = Some(p),
            R::SetCursorRectangle { x, y, width, height } => t.caret = [x, y, width, height],
            R::Commit => t.commits += 1,
            _ => {}
        }
    };
    WlDataDeviceManager, (), wl_data_device_manager::Request, |s, _o, r, _d, init| {
        match r {
            wl_data_device_manager::Request::CreateDataSource { id } => {
                let source = init.init(id, ());
                s.devices.mimes.insert(source.id().protocol_id(), Vec::new());
            }
            wl_data_device_manager::Request::GetDataDevice { id, .. } => s.devices.data = Some(init.init(id, ())),
            _ => {}
        }
    };
    WlDataDevice, (), wl_data_device::Request, |s, _o, r, _d, _init| {
        match r {
            wl_data_device::Request::SetSelection { source, serial } => {
                s.devices.selection = source.map(|source| (source, serial));
            }
            wl_data_device::Request::StartDrag { source, serial, icon, .. } => {
                s.devices.drag = Some(Drag { source, serial, icon });
            }
            _ => {}
        }
    };
    WlDataSource, (), wl_data_source::Request, |s, source, r, _d, _init| {
        if let wl_data_source::Request::Offer { mime_type } = r {
            s.devices.mimes.entry(source.id().protocol_id()).or_default().push(mime_type);
        }
    };
    WlDataOffer, (), wl_data_offer::Request, |s, _o, r, _d, _init| {
        use wl_data_offer::Request as R;
        match r {
            R::Receive { mime_type, fd } if mime_type == "stalls" => {
                // It may have been called off by now.
                _ = rustix::io::write(&fd, b"half");
                s.devices.stalled.push(fd);
            }
            // Every other type has its own name for content.
            R::Receive { mime_type, fd } => {
                rustix::io::write(&fd, format!("the {mime_type}").as_bytes()).expect("a reader");
            }
            R::Accept { mime_type, .. } => s.devices.accepted = Some(mime_type),
            R::SetActions { dnd_actions: WEnum::Value(all), preferred_action: WEnum::Value(one) } => {
                s.devices.actions = Some((all, one));
            }
            R::Finish => s.devices.finished = true,
            _ => {}
        }
    };
    ZwpPrimarySelectionDeviceManagerV1, (), zwp_primary_selection_device_manager_v1::Request, |s, _o, r, _d, init| {
        match r {
            zwp_primary_selection_device_manager_v1::Request::CreateSource { id } => {
                init.init(id, ());
            }
            zwp_primary_selection_device_manager_v1::Request::GetDevice { id, .. } => {
                s.devices.primary = Some(init.init(id, ()));
            }
            _ => {}
        }
    };
    ZwpPrimarySelectionDeviceV1, (), zwp_primary_selection_device_v1::Request, |s, _o, r, _d, _init| {
        if let zwp_primary_selection_device_v1::Request::SetSelection { source, .. } = r {
            s.devices.primary_selection = source;
        }
    };
}
