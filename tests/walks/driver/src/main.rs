//! Reads one command a line and answers each with `ok` once the compositor has it.
//! move X Y W H | press BTN | release BTN | wheel NOTCHES | wheelx NOTCHES | finger DX DY | lift | down CODE MASK | up CODE MASK
//! layout 0|1|2 (US, US with dead keys, Hebrew) | im on|off | preedit CURSOR TEXT | commit TEXT | sleep MS
use std::io::{BufRead, Write};
use std::os::fd::AsFd;
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_keyboard::{KeyState, KeymapFormat};
use wayland_client::protocol::wl_pointer::{Axis, AxisSource, ButtonState};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_misc::zwp_input_method_v2::client::zwp_input_method_manager_v2::ZwpInputMethodManagerV2;
use wayland_protocols_misc::zwp_input_method_v2::client::zwp_input_method_v2::{Event as ImEvent, ZwpInputMethodV2};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

const KEYMAP: &str = "xkb_keymap {\n xkb_keycodes { include \"evdev+aliases(qwerty)\" };\n xkb_types { include \"complete\" };\n xkb_compatibility { include \"complete\" };\n xkb_symbols { include \"pc+us+us(intl):2+il:3+inet(evdev)\" };\n};\n";

#[derive(Default)]
struct State {
    serial: u32,
    im_active: bool,
    surrounding: String,
}

macro_rules! ignore {
    ($($proxy:ty, $data:ty);*) => {$(
        impl Dispatch<$proxy, $data> for State {
            fn event(_: &mut State, _: &$proxy, _: <$proxy as Proxy>::Event, _: &$data, _: &Connection, _: &QueueHandle<State>) {}
        }
    )*};
}
ignore!(WlRegistry, GlobalListContents; WlSeat, (); ZwlrVirtualPointerManagerV1, (); ZwlrVirtualPointerV1, ();
    ZwpVirtualKeyboardManagerV1, (); ZwpVirtualKeyboardV1, (); ZwpInputMethodManagerV2, ());

impl Dispatch<ZwpInputMethodV2, ()> for State {
    fn event(state: &mut State, _: &ZwpInputMethodV2, event: ImEvent, _: &(), _: &Connection, _: &QueueHandle<State>) {
        match event {
            ImEvent::Activate => state.im_active = true,
            ImEvent::Deactivate => state.im_active = false,
            ImEvent::SurroundingText { text, cursor, anchor } => {
                state.surrounding = format!("{text}|{cursor}|{anchor}")
            }
            ImEvent::Done => state.serial += 1,
            _ => {}
        }
    }
}

fn main() {
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
    let walks = std::env::var("WALK_DIR").expect("WALK_DIR") + "/runs/";
    assert!(display.starts_with(&walks), "WAYLAND_DISPLAY is not a compositor of a walk");
    let connection = Connection::connect_to_env().expect("compositor");
    let (globals, mut queue) = registry_queue_init::<State>(&connection).expect("registry");
    let handle = queue.handle();
    let mut state = State::default();
    let seat: WlSeat = globals.bind(&handle, 1..=7, ()).expect("seat");
    let pointers: ZwlrVirtualPointerManagerV1 = globals.bind(&handle, 1..=2, ()).expect("virtual pointer");
    let pointer = pointers.create_virtual_pointer(Some(&seat), &handle, ());
    let keyboards: ZwpVirtualKeyboardManagerV1 = globals.bind(&handle, 1..=1, ()).expect("virtual keyboard");
    let keyboard = keyboards.create_virtual_keyboard(&seat, &handle, ());
    let methods: ZwpInputMethodManagerV2 = globals.bind(&handle, 1..=1, ()).expect("input methods");
    let mut method: Option<ZwpInputMethodV2> = None;
    let mut keymap = tempfile();
    keymap.write_all(KEYMAP.as_bytes()).and_then(|()| keymap.write_all(&[0])).expect("keymap");
    keyboard.keymap(KeymapFormat::XkbV1.into(), keymap.as_fd(), KEYMAP.len() as u32 + 1);
    queue.roundtrip(&mut state).expect("roundtrip");

    let mut group = 0;
    let mut fingers = Fingers::default();
    let start = Instant::now();
    for line in std::io::stdin().lock().lines() {
        let line = line.expect("a line");
        let (command, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let time = start.elapsed().as_millis() as u32;
        let numbers: Vec<f64> = rest.split(' ').filter_map(|n| n.parse().ok()).collect();
        let whole = |i: usize| numbers[i] as u32;
        match command {
            "move" => {
                pointer.motion_absolute(time, whole(0), whole(1), whole(2), whole(3));
                pointer.frame();
            }
            "press" => button(&pointer, time, whole(0), ButtonState::Pressed),
            "release" => button(&pointer, time, whole(0), ButtonState::Released),
            "wheel" | "wheelx" => {
                let axis = if command == "wheel" { Axis::VerticalScroll } else { Axis::HorizontalScroll };
                pointer.axis_source(AxisSource::Wheel);
                pointer.axis_discrete(time, axis, numbers[0] * 15.0, numbers[0] as i32);
                pointer.frame();
            }
            "finger" | "lift" => {
                let delta = (command == "finger").then(|| [numbers[0], numbers[1]]);
                fingers.frames(delta, |axis, by| {
                    // wlroots associates the virtual pointer's source with one axis.
                    // Combining both in a frame can mix finger and wheel and abort Sway.
                    pointer.axis_source(AxisSource::Finger);
                    match by {
                        Some(by) => pointer.axis(time, axis, by),
                        None => pointer.axis_stop(time, axis),
                    }
                    pointer.frame();
                });
            }
            "down" => {
                keyboard.key(time, whole(0), KeyState::Pressed.into());
                keyboard.modifiers(whole(1), 0, 0, group);
            }
            "up" => {
                keyboard.key(time, whole(0), KeyState::Released.into());
                keyboard.modifiers(whole(1), 0, 0, group);
            }
            "layout" => {
                group = whole(0);
                keyboard.modifiers(0, 0, 0, group);
            }
            "im" => match (rest, method.take()) {
                ("on", None) => {
                    state.serial = 0;
                    method = Some(methods.get_input_method(&seat, &handle, ()));
                }
                ("on", kept) => method = kept,
                (_, Some(old)) => old.destroy(),
                _ => {}
            },
            "preedit" | "commit" => {
                queue.roundtrip(&mut state).expect("roundtrip");
                let method = method.as_ref().expect("im on first");
                if command == "commit" {
                    method.commit_string(rest.to_owned());
                } else {
                    let (cursor, text) = rest.split_once(' ').unwrap_or((rest, ""));
                    let cursor = cursor.parse().expect("a cursor");
                    method.set_preedit_string(text.to_owned(), cursor, cursor);
                }
                method.commit(state.serial);
            }
            "sleep" => std::thread::sleep(Duration::from_secs_f64(numbers[0] / 1000.0)),
            other => panic!("unknown command {other}"),
        }
        queue.roundtrip(&mut state).expect("roundtrip");
        println!("ok im={} {}", state.im_active, state.surrounding.replace('\n', "\\n"));
    }
}

fn button(pointer: &ZwlrVirtualPointerV1, time: u32, code: u32, state: ButtonState) {
    pointer.button(time, code, state);
    pointer.frame();
}

fn tempfile() -> std::fs::File {
    let path = std::env::temp_dir().join(format!("walkdrive-keymap-{}", std::process::id()));
    let file = std::fs::File::options().read(true).write(true).create_new(true).open(&path).expect("keymap file");
    std::fs::remove_file(path).expect("keymap file");
    file
}

#[derive(Default)]
struct Fingers([bool; 2]);

impl Fingers {
    fn frames(&mut self, delta: Option<[f64; 2]>, mut emit: impl FnMut(Axis, Option<f64>)) {
        for (i, axis) in [Axis::HorizontalScroll, Axis::VerticalScroll].into_iter().enumerate() {
            if let Some(by) = delta {
                if by[i] != 0.0 {
                    self.0[i] = true;
                    emit(axis, Some(by[i]));
                }
            } else if std::mem::take(&mut self.0[i]) {
                emit(axis, None);
            }
        }
    }
}

#[test]
fn lift_stops_only_scrolled_axes_once_in_separate_frames() {
    use Axis::{HorizontalScroll as H, VerticalScroll as V};
    let mut fingers = Fingers::default();
    let mut frames = Vec::new();
    for delta in [Some([0., 10.]), None, None, Some([1., 2.]), Some([1., 0.]), None] {
        fingers.frames(delta, |axis, by| frames.push((axis, by)));
    }
    assert_eq!(frames, [(V, Some(10.)), (V, None), (H, Some(1.)), (V, Some(2.)), (H, Some(1.)), (H, None), (V, None)]);
}
