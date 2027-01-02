//! Input for the worker, and what it may do on account of it.

use std::cell::{LazyCell, RefCell};
use std::collections::VecDeque;
use std::os::fd::OwnedFd;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kbvm::xkb::Context;
use kbvm::xkb::diagnostic::Diagnostic;
use rune_wayland::__bindings::all::{
    wl_keyboard, wl_pointer, wl_seat, wp_cursor_shape_device_v1, wp_cursor_shape_manager_v1,
};

use super::objects::Object;
use super::{Call, Done, Server, sealed, time};
use crate::window::{HeldModifiers, Input, Key, Keyboard, Wheel, WindowEvent};

/// How long a press stays something a worker can answer with a popup that takes input.
const ANSWERED: Duration = Duration::from_secs(5);
const INPUTS: usize = 32;
/// Keys a second and milliseconds before the first, until the user's are known.
const REPEAT: (i32, i32) = (25, 400);
/// How far a notch of a wheel scrolls, as libinput has it.
const NOTCH: f64 = 15.0;
/// The numbers of `wp_cursor_shape`, and none.
const HIDDEN: u32 = 0;
const USUAL: u32 = 1;
const VERTICAL: u32 = 0;
const HORIZONTAL: u32 = 1;

/// A press or release the worker was told of.
struct Given {
    serial: u32,
    /// The user interface's number of it, or of the press that a release of a key ends. `None` for a release of a button.
    press: Option<u64>,
    at: Instant,
}

#[derive(Default)]
pub struct Seat {
    /// The surface the pointer is on.
    pointer: Option<Key>,
    position: (f64, f64),
    entered: u32,
    /// Of notches that aren't whole yet, for workers that know only whole ones.
    remainder: (i32, i32),
    shape: u32,
    /// The surface that has the keyboard.
    pub focus: Option<Key>,
    /// Those that are held, with the user interface's numbers of their presses.
    keys: Vec<(u32, u64)>,
    given: VecDeque<Given>,
    keyboard: Option<Keyboard>,
    keymap: Option<Rc<Keymap>>,
}

/// The same for all workers, in a file nobody can change.
struct Keymap {
    text: Arc<[u8]>,
    file: Rc<OwnedFd>,
    size: u32,
}

fn keymap(text: &Arc<[u8]>) -> Option<Rc<Keymap>> {
    thread_local! {
        static LAST: RefCell<Weak<Keymap>> = const { RefCell::new(Weak::new()) };
    }
    if let Some(last) = LAST.with_borrow(Weak::upgrade).filter(|last| last.text == *text) {
        return Some(last);
    }
    let bytes = [text, [0].as_slice()].concat();
    let file = sealed("keymap", &bytes)?;
    let new = Rc::new(Keymap { text: text.clone(), file: Rc::new(file), size: u32::try_from(bytes.len()).ok()? });
    LAST.set(Rc::downgrade(&new));
    Some(new)
}

/// For a worker whose user has no keyboard, or one that isn't known yet: what the system has for that, as xkb's own
/// library picks it.
fn usual_keymap() -> Arc<[u8]> {
    thread_local! {
        static TEXT: LazyCell<Arc<[u8]>> = LazyCell::new(|| {
            let keymap = Context::builder().build().keymap_from_names(Vec::<Diagnostic>::new(), None, None, None, None);
            format!("{}\n", keymap.format()).into_bytes().into()
        });
    }
    TEXT.with(|text| (**text).clone())
}

impl Seat {
    /// The press with this serial, if it was just now.
    pub fn press(&self, serial: u32) -> Option<u64> {
        self.recent(serial)?.press
    }

    /// Whether the worker was given a press or a release with this serial just now.
    pub fn had_input(&self, serial: u32) -> bool {
        self.recent(serial).is_some()
    }

    fn recent(&self, serial: u32) -> Option<&Given> {
        self.given.iter().find(|given| given.serial == serial && given.at.elapsed() <= ANSWERED)
    }

    fn give(&mut self, serial: u32, press: Option<u64>) {
        if self.given.len() >= INPUTS {
            self.given.pop_front();
        }
        self.given.push_back(Given { serial, press, at: Instant::now() });
    }

    /// No input goes to it any more.
    pub fn lose(&mut self, surface: Key) {
        if self.pointer == Some(surface) {
            self.pointer = None;
            self.remainder = (0, 0);
        }
        if self.focus == Some(surface) {
            self.focus = None;
            self.keys.clear();
        }
    }
}

impl Server {
    pub(super) fn seat_bound(&mut self, id: u32, version: u32) {
        let able = u32::from(wl_seat::Capability::Pointer) | u32::from(wl_seat::Capability::Keyboard);
        self.out.event(id, wl_seat::EVT_CAPABILITIES_OPCODE).uint(able).done();
        if version >= wl_seat::EVT_NAME_SINCE {
            self.out.event(id, wl_seat::EVT_NAME_OPCODE).text("sandbox").done();
        }
    }

    pub(super) fn seat(&mut self, call: &mut Call) -> Done {
        match call.opcode {
            wl_seat::REQ_GET_POINTER_OPCODE => {
                let id = call.uint()?;
                self.create(id, Object::Pointer, call.version)?;
                if let Some(surface) = self.seat.pointer {
                    self.pointer_entered(surface, &[(id, call.version)]);
                }
            }
            wl_seat::REQ_GET_KEYBOARD_OPCODE => {
                let id = call.uint()?;
                self.create(id, Object::Keyboard, call.version)?;
                let new = [(id, call.version)];
                self.send_keymap(&new);
                self.send_repeat(&new);
                if let Some(surface) = self.seat.focus {
                    self.keyboard_entered(surface, &new);
                }
            }
            wl_seat::REQ_GET_TOUCH_OPCODE => {
                return call.wrong(wl_seat::Error::MissingCapability, "the seat has no touch device");
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn pointer(&mut self, call: &mut Call) -> Done {
        if call.opcode == wl_pointer::REQ_SET_CURSOR_OPCODE {
            let serial = call.uint()?;
            // A picture of the worker's own isn't shown.
            if call.object(&self.objects)?.is_none() {
                self.set_shape(serial, HIDDEN)?;
            }
        }
        Ok(())
    }

    pub(super) fn cursors(&mut self, call: &mut Call) -> Done {
        if call.opcode == wp_cursor_shape_manager_v1::REQ_GET_POINTER_OPCODE {
            self.create(call.uint()?, Object::Cursor, call.version)?;
        }
        Ok(())
    }

    pub(super) fn cursor(&mut self, call: &mut Call) -> Done {
        if call.opcode == wp_cursor_shape_device_v1::REQ_SET_SHAPE_OPCODE {
            let (serial, shape) = (call.uint()?, call.uint()?);
            if !(USUAL..=wp_cursor_shape_device_v1::Shape::ZoomOut.into()).contains(&shape) {
                return call.wrong(wp_cursor_shape_device_v1::Error::InvalidShape, "not a shape");
            }
            self.set_shape(serial, shape)?;
        }
        Ok(())
    }

    fn set_shape(&mut self, serial: u32, shape: u32) -> Done {
        if let Some(surface) = self.seat.pointer
            && serial == self.seat.entered
            && std::mem::replace(&mut self.seat.shape, shape) != shape
        {
            self.count(1)?;
            self.say(WindowEvent::Cursor { surface, shape });
        }
        Ok(())
    }

    pub(super) fn input(&mut self, key: Key, input: Input) -> Done {
        if !self.surfaces.contains_key(&key) {
            return Ok(());
        }
        let (on_pointer, on_keyboard) = (self.seat.pointer == Some(key), self.seat.focus == Some(key));
        match input {
            Input::PointerEnter(x, y) if !on_pointer => {
                self.pointer_left();
                let serial = self.next_serial();
                let seat = &mut self.seat;
                (seat.pointer, seat.position, seat.entered, seat.shape) = (Some(key), (x, y), serial, USUAL);
                let pointers = self.objects.all(Object::Pointer);
                self.pointer_entered(key, &pointers);
            }
            Input::PointerEnter(x, y) | Input::PointerMove(x, y) if on_pointer => {
                self.seat.position = (x, y);
                for (id, version) in self.objects.all(Object::Pointer) {
                    let event = self.out.event(id, wl_pointer::EVT_MOTION_OPCODE);
                    event.uint(time()).fixed(x).fixed(y).done();
                    self.end_frame(id, version);
                }
            }
            Input::PointerLeave if on_pointer => self.pointer_left(),
            Input::Button { button, pressed, press } if on_pointer => {
                let serial = self.next_serial();
                self.seat.give(serial, pressed.then_some(press));
                for (id, version) in self.objects.all(Object::Pointer) {
                    let event = self.out.event(id, wl_pointer::EVT_BUTTON_OPCODE);
                    event.uint(serial).uint(time()).uint(button).uint(pressed.into()).done();
                    self.end_frame(id, version);
                }
            }
            Input::Wheel(wheel) if on_pointer => self.wheel(wheel),
            Input::KeyboardEnter if !on_keyboard => {
                self.keyboard_left();
                self.seat.focus = Some(key);
                let keyboards = self.objects.all(Object::Keyboard);
                self.keyboard_entered(key, &keyboards);
            }
            Input::KeyboardLeave if on_keyboard => self.keyboard_left(),
            Input::Key { key, pressed, press, pastes } if on_keyboard => {
                // The press of a release that comes alone went somewhere else: it would confuse the worker.
                let keys = &mut self.seat.keys;
                let press = match keys.iter().position(|(held, _)| *held == key) {
                    None if pressed => {
                        keys.push((key, press));
                        press
                    }
                    Some(at) if !pressed => keys.remove(at).1,
                    _ => return Ok(()),
                };
                if let Some(text) = pastes.filter(|_| pressed) {
                    self.paste(text)?;
                }
                let serial = self.next_serial();
                // Compositors take the serial of a key's release for a popup too, GNOME's only that once the key is up. So
                // programs send the last one they have.
                self.seat.give(serial, Some(press));
                for (id, _) in self.objects.all(Object::Keyboard) {
                    let event = self.out.event(id, wl_keyboard::EVT_KEY_OPCODE);
                    event.uint(serial).uint(time()).uint(key).uint(pressed.into()).done();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn end_frame(&mut self, pointer: u32, version: u32) {
        if version >= wl_pointer::EVT_FRAME_SINCE {
            self.out.event(pointer, wl_pointer::EVT_FRAME_OPCODE).done();
        }
    }

    fn pointer_entered(&mut self, surface: Key, pointers: &[(u32, u32)]) {
        let Some(surface) = self.surfaces.get(&surface).map(|surface| surface.id) else { return };
        let (x, y) = self.seat.position;
        for (id, version) in pointers {
            let event = self.out.event(*id, wl_pointer::EVT_ENTER_OPCODE);
            event.uint(self.seat.entered).uint(surface).fixed(x).fixed(y).done();
            self.end_frame(*id, *version);
        }
    }

    fn pointer_left(&mut self) {
        let Some(surface) = self.seat.pointer.take() else { return };
        if self.seat.shape != USUAL && self.surfaces.contains_key(&surface) {
            self.say(WindowEvent::Cursor { surface, shape: USUAL });
        }
        self.seat.remainder = (0, 0);
        let serial = self.next_serial();
        let Some(surface) = self.surfaces.get(&surface).map(|surface| surface.id) else { return };
        for (id, version) in self.objects.all(Object::Pointer) {
            self.out.event(id, wl_pointer::EVT_LEAVE_OPCODE).uint(serial).uint(surface).done();
            self.end_frame(id, version);
        }
    }

    fn wheel(&mut self, wheel: Wheel) {
        let none = wheel.angle == (0.0, 0.0);
        // Only fingers have pixels, which are none for less than half of one.
        let pixels = wheel.pixels;
        let fingers = pixels.is_some() || (none && wheel.ended);
        // Wayland scrolls down and right on positive values, Qt the other way around.
        let angle = (-wheel.angle.0.round() as i32, -wheel.angle.1.round() as i32);
        let mut notches = (0, 0);
        if !fingers {
            let left = &mut self.seat.remainder;
            *left = (left.0.saturating_add(angle.0), left.1.saturating_add(angle.1));
            notches = (left.0 / 120, left.1 / 120);
            *left = (left.0 % 120, left.1 % 120);
        }
        let time = time();
        for (id, version) in self.objects.all(Object::Pointer) {
            if version >= wl_pointer::EVT_AXIS_SOURCE_SINCE {
                let source = if fingers { wl_pointer::AxisSource::Finger } else { wl_pointer::AxisSource::Wheel };
                self.out.event(id, wl_pointer::EVT_AXIS_SOURCE_OPCODE).uint(source.into()).done();
            }
            let (x, y) = pixels.unwrap_or_default();
            for (axis, pixels, angle, notches) in
                [(VERTICAL, y, angle.1, notches.1), (HORIZONTAL, x, angle.0, notches.0)]
            {
                let mut way = f64::from(angle) / 120.0 * NOTCH;
                if fingers {
                    way = -pixels;
                } else if angle != 0 && version >= wl_pointer::EVT_AXIS_VALUE120_SINCE {
                    self.out.event(id, wl_pointer::EVT_AXIS_VALUE120_OPCODE).uint(axis).int(angle).done();
                } else if notches != 0 && version >= wl_pointer::EVT_AXIS_DISCRETE_SINCE {
                    self.out.event(id, wl_pointer::EVT_AXIS_DISCRETE_OPCODE).uint(axis).int(notches).done();
                }
                if way != 0.0 {
                    self.out.event(id, wl_pointer::EVT_AXIS_OPCODE).uint(time).uint(axis).fixed(way).done();
                }
                if fingers && wheel.ended && version >= wl_pointer::EVT_AXIS_STOP_SINCE {
                    self.out.event(id, wl_pointer::EVT_AXIS_STOP_OPCODE).uint(time).uint(axis).done();
                }
            }
            self.end_frame(id, version);
        }
    }

    fn keyboard_entered(&mut self, surface: Key, keyboards: &[(u32, u32)]) {
        let Some(surface) = self.surfaces.get(&surface).map(|surface| surface.id) else { return };
        let serial = self.next_serial();
        for (id, _) in keyboards {
            // Without the keys that are held: they were pressed for something else.
            self.out.event(*id, wl_keyboard::EVT_ENTER_OPCODE).uint(serial).uint(surface).array(&[]).done();
        }
        self.send_modifiers(keyboards);
    }

    fn keyboard_left(&mut self) {
        let Some(surface) = self.seat.focus.take() else { return };
        self.seat.keys.clear();
        let serial = self.next_serial();
        let Some(surface) = self.surfaces.get(&surface).map(|surface| surface.id) else { return };
        for (id, _) in self.objects.all(Object::Keyboard) {
            self.out.event(id, wl_keyboard::EVT_LEAVE_OPCODE).uint(serial).uint(surface).done();
        }
    }

    fn send_modifiers(&mut self, keyboards: &[(u32, u32)]) {
        let held = self.seat.keyboard.as_ref().map(|keyboard| keyboard.held).unwrap_or_default();
        let HeldModifiers { depressed, latched, locked, group } = held;
        let serial = self.next_serial();
        for (id, _) in keyboards {
            let event = self.out.event(*id, wl_keyboard::EVT_MODIFIERS_OPCODE).uint(serial);
            event.uint(depressed).uint(latched).uint(locked).uint(group).done();
        }
    }

    fn send_keymap(&mut self, keyboards: &[(u32, u32)]) {
        if keyboards.is_empty() {
            return;
        }
        if self.seat.keymap.is_none() {
            self.seat.keymap = keymap(&usual_keymap());
        }
        let Some(keymap) = &self.seat.keymap else { return };
        let format = wl_keyboard::KeymapFormat::XkbV1.into();
        for (id, _) in keyboards {
            let event = self.out.event(*id, wl_keyboard::EVT_KEYMAP_OPCODE);
            event.uint(format).file(keymap.file.clone()).uint(keymap.size).done();
        }
    }

    fn send_repeat(&mut self, keyboards: &[(u32, u32)]) {
        let (rate, delay) = self.seat.keyboard.as_ref().map_or(REPEAT, |keyboard| keyboard.repeat);
        for (id, version) in keyboards {
            if *version >= wl_keyboard::EVT_REPEAT_INFO_SINCE {
                self.out.event(*id, wl_keyboard::EVT_REPEAT_INFO_OPCODE).int(rate).int(delay).done();
            }
        }
    }

    pub(super) fn keyboard_changed(&mut self, keyboard: Option<Keyboard>) {
        let before = std::mem::replace(&mut self.seat.keyboard, keyboard);
        let part = |keyboard: &Option<Keyboard>| {
            keyboard.clone().unwrap_or(Keyboard { keymap: None, held: HeldModifiers::default(), repeat: REPEAT })
        };
        let (before, now) = (part(&before), part(&self.seat.keyboard));
        let keyboards = self.objects.all(Object::Keyboard);
        if now.keymap != before.keymap {
            self.seat.keymap = now.keymap.as_ref().and_then(keymap);
            self.send_keymap(&keyboards);
        }
        if now.repeat != before.repeat {
            self.send_repeat(&keyboards);
        }
        // After a new keymap, which begins with none held.
        if self.seat.focus.is_some() && (now.held != before.held || now.keymap != before.keymap) {
            self.send_modifiers(&keyboards);
        }
    }
}
