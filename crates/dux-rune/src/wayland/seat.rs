//! The seat: its pointer, touches and gestures. A second seat is left alone, as QML knows one pointer and one focus.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use dux_scene::{InputEvent, Modifiers, Platform, Point, ScrollPhase, TouchPhase};
use rune_wayland::protocol::{
    wl_pointer::{self, Axis, AxisRelativeDirection, AxisSource, ButtonState, WlPointer},
    wl_registry::WlRegistry,
    wl_seat::{self, Capability, WlSeat},
    wl_touch::{self, WlTouch},
};
use rune_wayland::wp::{
    cursor_shape::v1::client::{
        wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    pointer_gestures::zv1::client::{
        zwp_pointer_gesture_pinch_v1::{self, ZwpPointerGesturePinchV1},
        zwp_pointer_gestures_v1::ZwpPointerGesturesV1,
    },
};
use rune_wayland::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop};

use super::RunePlatform;
use super::data::Device;
use super::frame::Part;
use super::keyboard::Keyboard;
use super::keys;
use super::link::{Link, State};
use super::text_input::TextInput;
use super::units;
use super::window::{Of, WlWindow};

/// Eighths of a degree to a pixel of touchpad scrolling, as Qt counts them.
const ANGLE: f64 = 12.0;
const LEFT: u32 = 0x110;
const RIGHT: u32 = 0x111;

#[derive(Clone, Copy)]
pub struct Press {
    /// In this process.
    pub number: u64,
    /// Of a key that is up again it is that of the last release. GNOME takes no other by then.
    pub serial: u32,
    by: By,
}

#[derive(Clone, Copy, PartialEq)]
pub enum By {
    Pointer,
    Key(u32),
    /// It is up again.
    Typed,
}

pub(crate) struct Seat {
    pub id: u32,
    pub wl: WlSeat,
    /// Of the last key, button or touch, for requests that need the user's doing.
    pub serial: Cell<Option<u32>>,
    /// The window `serial` went to.
    pub input: Cell<Option<Of>>,
    pub activation_serial: Cell<Option<u32>>,
    /// Of the last button or touch, which moves, resizes and drags go on from.
    pub press: Cell<Option<u32>>,
    /// Of a key, a button or a finger.
    pub last_press: Cell<Option<Press>>,
    pub pointer: Pointer,
    pub keyboard: Keyboard,
    pub text: TextInput,
    pub data: Device,
    touch: RefCell<Option<WlTouch>>,
    touches: RefCell<BTreeMap<i32, (Of, Point)>>,
    /// The surfaces that wait for the end of a frame.
    touched: RefCell<Vec<Of>>,
}

struct Devices {
    wl: WlPointer,
    shape: Option<WpCursorShapeDeviceV1>,
    pinch: Option<ZwpPointerGesturePinchV1>,
}

#[derive(Default)]
pub(crate) struct Pointer {
    devices: RefCell<Option<Devices>>,
    over: Cell<Option<Of>>,
    entered: Cell<u32>,
    /// The handler may set the cursor during the very move that entered the surface.
    cursor: Cell<Option<Option<Shape>>>,
    /// On the surface, title bar included.
    at: Cell<Point>,
    part: Cell<Option<Part>>,
    /// The window the compositor has the mouse on while a menu of it gets the events, and where the menu is on it.
    lent: Cell<Option<(Of, Point)>>,
    /// Buttons that went down on the content, in `Qt.MouseButton` bits.
    held: Cell<u32>,
    /// The button of the title bar that is held down.
    pressed: Cell<Option<Part>>,
    /// When the title bar was last clicked, for a double click.
    clicked: Cell<Option<u32>>,
    scroll: RefCell<Scroll>,
    /// Fingers are on the touchpad, scrolling.
    scrolling: Cell<bool>,
    /// What the last whole pixels left over.
    unscrolled: Cell<Point>,
    pinched: Cell<(f64, f64)>,
}

/// What came of scrolling since the last `frame`. Across and down.
#[derive(Default)]
struct Scroll {
    pixels: Point,
    notches: Point,
    source: Option<AxisSource>,
    stopped: bool,
    inverted: bool,
    time: u32,
}

impl Scroll {
    fn add(&mut self, axis: Axis, pixels: f64, notches: f64) {
        let across = axis == Axis::HorizontalScroll;
        let (p, n) =
            if across { (&mut self.pixels.x, &mut self.notches.x) } else { (&mut self.pixels.y, &mut self.notches.y) };
        *p += pixels;
        *n += notches;
    }
}

impl Seat {
    pub fn bind(link: &Link, registry: &WlRegistry, name: u32, version: u32) -> Rc<Self> {
        let wl: WlSeat = registry.bind(name, version.min(9), &link.qh, ());
        Rc::new(Self {
            id: name,
            serial: Cell::new(None),
            input: Cell::new(None),
            activation_serial: Cell::new(None),
            press: Cell::new(None),
            last_press: Cell::new(None),
            pointer: Pointer::default(),
            keyboard: Keyboard::default(),
            text: TextInput::new(link, &wl),
            data: Device::new(link, &wl),
            touch: RefCell::default(),
            touches: RefCell::default(),
            touched: RefCell::default(),
            wl,
        })
    }

    pub fn note_input(&self, serial: u32, of: Option<Of>) {
        self.serial.set(Some(serial));
        self.input.set(of);
        self.activation_serial.set(Some(serial));
    }

    pub fn note_press(&self, platform: &RunePlatform, serial: u32, by: By) {
        let number = platform.presses.get() + 1;
        platform.presses.set(number);
        self.last_press.set(Some(Press { number, serial, by }));
    }

    pub fn note_key_release(&self, serial: u32, key: u32) {
        if let Some(press) = self.last_press.get().filter(|press| [By::Key(key), By::Typed].contains(&press.by)) {
            self.last_press.set(Some(Press { serial, by: By::Typed, ..press }));
        }
    }

    /// The input that another application is started by, and its window. Before any, the pointer's arrival will do.
    pub fn origin(&self) -> Option<(u32, Option<Of>)> {
        let arrival = || Some((self.activation_serial.get()?, self.pointer.over.get()));
        self.serial.get().map(|serial| (serial, self.input.get())).or_else(arrival)
    }

    pub fn release(&self) {
        self.set_pointer(None);
        self.keyboard.set(None);
        self.set_touch(None);
        self.text.release();
        self.data.release();
        if self.wl.version() >= 5 {
            self.wl.release();
        }
    }

    fn set_pointer(&self, devices: Option<Devices>) {
        let Some(old) = self.pointer.devices.replace(devices) else { return };
        if let Some(s) = old.shape {
            s.destroy();
        }
        if let Some(p) = old.pinch {
            p.destroy();
        }
        if old.wl.version() >= 3 {
            old.wl.release();
        }
    }

    fn set_touch(&self, touch: Option<WlTouch>) {
        self.touches.borrow_mut().clear();
        if let Some(old) = self.touch.replace(touch)
            && old.version() >= 3
        {
            old.release();
        }
    }

    pub fn has_finger_on(&self, w: &WlWindow) -> bool {
        self.touches.borrow().values().any(|(of, _)| w.is_life(of))
    }

    /// A drag from the window takes its fingers with it.
    pub fn give_up_fingers(&self, w: &WlWindow) -> Vec<(i32, Point)> {
        let o = w.origin();
        let gone = |t: &(Of, Point)| w.is_life(&t.0);
        let mut touches = self.touches.borrow_mut();
        touches.extract_if(.., |_, t| gone(t)).map(|(id, (_, at))| (id, Point::new(at.x - o.x, at.y - o.y))).collect()
    }

    /// The compositor may take a device away without an end to what was going on with it.
    pub fn let_go(&self, platform: &RunePlatform) {
        self.pointer.left(platform, self.data.is_dragging());
        self.cancel_touches(platform);
    }

    fn tell_touch(&self, platform: &RunePlatform, of: Of, id: i32, at: Point, phase: TouchPhase, time: u32) {
        let Some(w) = platform.alive(&of) else { return };
        let o = w.origin();
        let pos = Point::new(at.x - o.x, at.y - o.y);
        let pressure = if phase == TouchPhase::End { 0.0 } else { 1.0 };
        w.handler.input(InputEvent::Touch { id: id as u64, phase, pos, pressure, time_ms: time.into() });
        let mut touched = self.touched.borrow_mut();
        if !touched.contains(&of) {
            touched.push(of);
        }
    }

    fn end_touch_frame(&self, platform: &RunePlatform) {
        let touched = self.touched.take();
        for w in touched.iter().filter_map(|of| platform.alive(of)) {
            w.handler.input(InputEvent::TouchFrame);
        }
    }

    fn cancel_touches(&self, platform: &RunePlatform) {
        for (id, (of, at)) in self.touches.take() {
            self.tell_touch(platform, of, id, at, TouchPhase::Cancel, 0);
        }
        self.end_touch_frame(platform);
    }

    fn follow(&self, platform: &RunePlatform, link: &Link, has: Capability) {
        let qh = &link.qh;
        let pointer = self.pointer.devices.borrow().is_some();
        if has.contains(Capability::Pointer) != pointer {
            self.pointer.left(platform, self.data.is_dragging());
            self.set_pointer(has.contains(Capability::Pointer).then(|| {
                let wl = self.wl.get_pointer(qh, ());
                Devices {
                    shape: link.shapes.as_ref().map(|s| s.get_pointer(&wl, qh, ())),
                    pinch: link.gestures.as_ref().map(|g| g.get_pinch_gesture(&wl, qh, ())),
                    wl,
                }
            }));
        }
        if has.contains(Capability::Keyboard) != self.keyboard.is_there() {
            let before = self.keyboard.state();
            self.keyboard.set(has.contains(Capability::Keyboard).then(|| self.wl.get_keyboard(qh, ())));
            if before != self.keyboard.state() {
                platform.app_event(dux_scene::AppEvent::KeyboardChanged);
            }
        }
        if has.contains(Capability::Touch) != self.touch.borrow().is_some() {
            self.cancel_touches(platform);
            self.set_touch(has.contains(Capability::Touch).then(|| self.wl.get_touch(qh, ())));
        }
    }

    /// Does what a press on a title bar or an edge is for. Buttons wait for the release.
    fn press_frame(&self, w: &WlWindow, part: Part, serial: u32) {
        match part {
            Part::Content | Part::Minimize | Part::Maximize | Part::Close => {}
            Part::Bar => {
                w.top(|top| top._move(&self.wl, serial));
            }
            Part::Edge(edges) => w.resize_from(&self.wl, serial, edges),
        }
    }
}

impl Seat {
    /// The mouse was over a popup that is gone: now it is over what lies behind. Some compositors say so only once it
    /// moves.
    pub fn uncovered(&self, popup: &WlWindow) {
        let p = &self.pointer;
        if popup.of().is_some()
            || p.held.get() != 0
            || p.over.get().is_none_or(|of| of.window != dux_scene::Window::id(popup))
        {
            return;
        }
        let Some((w, at)) = popup.behind(p.at.get()) else { return };
        p.lent.set(None);
        p.over.set(w.of());
        p.at.set(at);
        p.part.set(None);
        p.moved(&w, self.keyboard.modifiers(), 0);
    }
}

impl Pointer {
    pub fn is_over(&self, w: &WlWindow) -> bool {
        self.over.get().is_some_and(|of| w.is_life(&of))
    }

    /// A press on what a menu covers is for the menu.
    fn lend(&self, platform: &RunePlatform, w: &Rc<WlWindow>, modifiers: Modifiers, time: u32) -> Option<Rc<WlWindow>> {
        let (menu, by) = platform.menu_at(w, self.at.get()).filter(|_| self.held.get() == 0)?;
        let lent = self.lent.get().map_or((self.over.get()?, by), |(of, o)| (of, Point::new(o.x + by.x, o.y + by.y)));
        w.set_hover(None);
        if self.part.take() == Some(Part::Content) {
            w.handler.input(InputEvent::PointerLeave);
        }
        self.lent.set(Some(lent));
        self.over.set(menu.life());
        self.at.set(Point::new(self.at.get().x - by.x, self.at.get().y - by.y));
        self.moved(&menu, modifiers, time);
        Some(menu)
    }

    fn give_back(&self, platform: &RunePlatform) {
        let Some((of, by)) = self.lent.take() else { return };
        if let Some(menu) = self.over.get().and_then(|of| platform.alive(&of)) {
            menu.set_hover(None);
            menu.handler.input(InputEvent::PointerLeave);
        }
        self.over.set(Some(of));
        self.at.set(Point::new(self.at.get().x + by.x, self.at.get().y + by.y));
        self.part.set(None);
    }

    /// Where it is on the content of the window under it.
    fn on(&self, w: &WlWindow) -> Point {
        let (at, o) = (self.at.get(), w.origin());
        Point::new(at.x - o.x, at.y - o.y)
    }

    fn part_under(&self, w: &WlWindow) -> Part {
        if self.held.get() != 0 { Part::Content } else { w.part(self.at.get()) }
    }

    fn moved(&self, w: &WlWindow, modifiers: Modifiers, time: u32) {
        let part = self.part_under(w);
        let was = self.part.replace(Some(part));
        w.set_hover(Some(part));
        if part == Part::Content {
            w.handler.input(InputEvent::PointerMove { pos: self.on(w), modifiers, time_ms: time.into() });
        } else if was == Some(Part::Content) {
            w.handler.input(InputEvent::PointerLeave);
        }
        if was != Some(part) {
            self.show_cursor(w);
        }
    }

    pub fn show_cursor(&self, w: &WlWindow) {
        let shape = match self.part.get() {
            Some(Part::Edge(edges)) => Some(keys::edge_cursor(edges)),
            Some(Part::Content) => keys::cursor(w.cursor()),
            _ => Some(Shape::Default),
        };
        self.set_shape(shape);
    }

    pub fn reset_cursor(&self) {
        self.set_shape(Some(Shape::Default));
    }

    fn set_shape(&self, shape: Option<Shape>) {
        let devices = self.devices.borrow();
        let Some(d) = &*devices else { return };
        if self.cursor.replace(Some(shape)) == Some(shape) {
            return;
        }
        match (shape, &d.shape) {
            (Some(shape), Some(device)) => device.set_shape(self.entered.get(), shape),
            (Some(_), None) => {}
            (None, _) => d.wl.set_cursor(self.entered.get(), None, 0, 0),
        }
    }

    fn left(&self, platform: &RunePlatform, dragging: bool) {
        self.lent.set(None);
        let over = self.over.take().and_then(|of| platform.alive(&of));
        let part = self.part.take();
        let held = self.held.take();
        self.pressed.set(None);
        self.scrolling.set(false);
        self.scroll.take();
        let Some(w) = over else { return };
        w.set_hover(None);
        // The compositor took the pointer, for a move or a menu of its own, and keeps the release. In Qt the button would stay down.
        if held != 0 && !dragging {
            w.handler.input(InputEvent::PointerCancel);
        }
        if part == Some(Part::Content) {
            w.handler.input(InputEvent::PointerLeave);
        }
    }

    /// A drag from here takes the buttons with it.
    pub fn give_up_buttons(&self) {
        self.held.set(0);
    }

    pub fn holds_button(&self) -> bool {
        self.held.get() != 0
    }

    fn scrolled(&self, w: &WlWindow, modifiers: Modifiers) {
        let s = self.scroll.take();
        if self.part.get() != Some(Part::Content) {
            return;
        }
        let pos = self.on(w);
        let turn = |phase, pixels: Option<Point>, angle: Point| {
            let time_ms = s.time.into();
            let inverted = s.inverted;
            crate::scroll::deliver(phase, angle, pixels, |angle, pixels| {
                w.handler.input(InputEvent::Wheel { pos, angle, pixels, inverted, phase, modifiers, time_ms })
            });
        };
        // A wheel turned towards the user scrolls down, which is less in Qt and more here.
        let back = |p: Point, by: f64| Point::new(0.0 - (p.x * by).round(), 0.0 - (p.y * by).round());
        let moved = s.pixels != Point::default() || s.notches != Point::default();
        let rest = self.unscrolled.get();
        let exact = Point::new(s.pixels.x + rest.x, s.pixels.y + rest.y);
        let pixels = back(exact, 1.0);
        self.unscrolled.set(if s.stopped {
            Point::default()
        } else {
            Point::new(exact.x + pixels.x, exact.y + pixels.y)
        });
        if s.source != Some(AxisSource::Finger) {
            if moved {
                let notched = s.notches != Point::default();
                let angle = if notched { back(s.notches, 1.0) } else { back(s.pixels, ANGLE) };
                turn(ScrollPhase::None, Some(pixels), angle);
            }
            return;
        }
        let none = Point::default();
        if moved {
            if !self.scrolling.replace(true) {
                turn(ScrollPhase::Begin, Some(none), none);
                turn(ScrollPhase::Begin, Some(none), none);
            }
            turn(ScrollPhase::Update, Some(pixels), back(s.pixels, ANGLE));
        }
        if s.stopped && self.scrolling.replace(false) {
            // Twice, as Qt on Wayland: a WheelHandler takes the first, and what it scrolled settles with the second.
            turn(ScrollPhase::End, Some(none), none);
            turn(ScrollPhase::End, Some(none), none);
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(state: &mut Self, wl: &WlSeat, event: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities } = event
            && let Some((seat, link)) = state.platform.seat().zip(state.platform.link())
            && seat.wl == *wl
        {
            seat.follow(&state.platform, &link, Capability::from_bits_truncate(capabilities.into()));
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        wl: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_pointer::Event as E;
        let platform = &state.platform;
        let Some(seat) = platform.seat() else { return };
        let p = &seat.pointer;
        let modifiers = seat.keyboard.modifiers();
        if let E::Enter { serial, surface, surface_x, surface_y } = &event {
            p.lent.set(None);
            p.over.set(Of::surface(surface));
            p.entered.set(*serial);
            seat.activation_serial.set(Some(*serial));
            p.cursor.set(None);
            p.at.set(units::place(*surface_x, *surface_y));
            p.part.set(None);
        }
        if let E::Leave { surface, .. } = &event {
            // It can be about a popup that is gone, with the mouse over what that uncovered.
            if p.lent.get().map(|l| l.0).or(p.over.get()) == Of::surface(surface)
                || p.over.get().and_then(|of| platform.alive(&of)).is_none()
            {
                p.left(platform, seat.data.is_dragging());
            }
            return;
        }
        if let E::Button { serial, state: WEnum::Value(ButtonState::Pressed), .. } = &event {
            seat.note_press(platform, *serial, By::Pointer);
        }
        let over = || p.over.get().and_then(|of| platform.alive(&of));
        // The compositor knows the menu by the next move, and says when the mouse is on it.
        if over().is_none() || p.held.get() == 0 && matches!(event, E::Motion { .. }) {
            p.give_back(platform);
        }
        let Some(mut w) = over() else { return };
        match event {
            E::Enter { .. } => p.moved(&w, modifiers, 0),
            E::Motion { time, surface_x, surface_y } => {
                let (at, by) = (units::place(surface_x, surface_y), p.lent.get().map_or(Point::default(), |l| l.1));
                p.at.set(Point::new(at.x - by.x, at.y - by.y));
                p.moved(&w, modifiers, time);
            }
            E::Button { serial, time, button, state: WEnum::Value(ButtonState::Pressed) } => {
                seat.note_input(serial, p.over.get());
                seat.press.set(Some(serial));
                if let Some(menu) = p.lend(platform, &w, modifiers, time) {
                    w = menu;
                }
                if platform.press_outside(&w) {
                    return;
                }
                let part = p.part_under(&w);
                if part == Part::Content {
                    let button = keys::button(button);
                    p.held.set(p.held.get() | button.0);
                    let pos = p.on(&w);
                    w.handler.input(InputEvent::PointerPress { pos, button, modifiers, time_ms: time.into() });
                    return;
                }
                let first = p.clicked.replace((button == LEFT && part == Part::Bar).then_some(time));
                match button {
                    LEFT if part == Part::Bar
                        && first.is_some_and(|t| time.wrapping_sub(t) < platform.double_click_ms()) =>
                    {
                        p.clicked.set(None);
                        w.toggle_maximized();
                    }
                    LEFT => {
                        p.pressed.set(Some(part));
                        seat.press_frame(&w, part, serial);
                    }
                    RIGHT if part == Part::Bar => {
                        let at = p.at.get();
                        w.top(|top| top.show_window_menu(&seat.wl, serial, at.x as i32, at.y as i32));
                    }
                    _ => {}
                }
            }
            E::Button { time, button, .. } => {
                let bit = keys::button(button);
                if p.held.get() & bit.0 != 0 {
                    p.held.set(p.held.get() & !bit.0);
                    let pos = p.on(&w);
                    w.handler.input(InputEvent::PointerRelease { pos, button: bit, modifiers, time_ms: time.into() });
                    if p.held.get() == 0 && p.part_under(&w) != Part::Content {
                        p.moved(&w, modifiers, time);
                    }
                    return;
                }
                if button == LEFT
                    && let Some(part) = p.pressed.take().filter(|part| *part == p.part_under(&w))
                {
                    w.press_button(part);
                }
            }
            E::Axis { time, axis: WEnum::Value(axis), value } => {
                let mut s = p.scroll.borrow_mut();
                s.time = time;
                s.add(axis, value, 0.0);
                drop(s);
                if wl.version() < 5 {
                    p.scrolled(&w, modifiers);
                }
            }
            E::AxisSource { axis_source: WEnum::Value(source) } => p.scroll.borrow_mut().source = Some(source),
            E::AxisStop { .. } => p.scroll.borrow_mut().stopped = true,
            E::AxisDiscrete { axis: WEnum::Value(axis), discrete } => {
                p.scroll.borrow_mut().add(axis, 0.0, f64::from(discrete) * 120.0);
            }
            E::AxisValue120 { axis: WEnum::Value(axis), value120 } => {
                p.scroll.borrow_mut().add(axis, 0.0, value120.into());
            }
            E::AxisRelativeDirection { direction: WEnum::Value(direction), .. } => {
                p.scroll.borrow_mut().inverted = direction == AxisRelativeDirection::Inverted;
            }
            E::Frame => p.scrolled(&w, modifiers),
            _ => {}
        }
    }
}

impl Dispatch<ZwpPointerGesturePinchV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpPointerGesturePinchV1,
        event: zwp_pointer_gesture_pinch_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_pointer_gesture_pinch_v1::Event as E;
        let Some(seat) = state.platform.seat() else { return };
        let p = &seat.pointer;
        let Some(w) = p.over.get().and_then(|of| state.platform.alive(&of)) else { return };
        let (phase, time) = match event {
            E::Begin { time, .. } => {
                p.pinched.set((1.0, 0.0));
                (TouchPhase::Begin, time)
            }
            E::Update { time, scale, rotation, .. } => {
                p.pinched.set((scale, p.pinched.get().1 + rotation));
                (TouchPhase::Update, time)
            }
            E::End { time, cancelled, .. } => (if cancelled == 0 { TouchPhase::End } else { TouchPhase::Cancel }, time),
            _ => return,
        };
        let (scale, rotation) = p.pinched.get();
        w.handler.input(InputEvent::Pinch { phase, pos: p.on(&w), scale, rotation, time_ms: time.into() });
    }
}

impl Dispatch<WlTouch, ()> for State {
    fn event(state: &mut Self, _: &WlTouch, event: wl_touch::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use wl_touch::Event as E;
        let platform = &state.platform;
        let Some(seat) = platform.seat() else { return };
        match event {
            E::Down { serial, time, surface, id, x, y } => {
                seat.note_input(serial, Of::surface(&surface));
                seat.note_press(platform, serial, By::Pointer);
                seat.press.set(Some(serial));
                let Some(of) = Of::surface(&surface) else { return };
                let Some(w) = platform.alive(&of) else { return };
                if platform.press_outside(&w) {
                    return;
                }
                let at = units::place(x, y);
                match w.part(at) {
                    Part::Content => {
                        seat.touches.borrow_mut().insert(id, (of, at));
                        seat.tell_touch(platform, of, id, at, TouchPhase::Begin, time);
                    }
                    part @ (Part::Minimize | Part::Maximize | Part::Close) => w.press_button(part),
                    part => seat.press_frame(&w, part, serial),
                }
            }
            E::Motion { time, id, x, y } => {
                let at = units::place(x, y);
                let of = seat.touches.borrow_mut().get_mut(&id).map(|t| {
                    t.1 = at;
                    t.0
                });
                if let Some(of) = of {
                    seat.tell_touch(platform, of, id, at, TouchPhase::Update, time);
                }
            }
            E::Up { time, id, .. } => {
                let gone = seat.touches.borrow_mut().remove(&id);
                if let Some((of, at)) = gone {
                    seat.tell_touch(platform, of, id, at, TouchPhase::End, time);
                }
            }
            E::Cancel => seat.cancel_touches(platform),
            E::Frame => seat.end_touch_frame(platform),
            _ => {}
        }
    }
}

delegate_noop!(State: ignore WpCursorShapeManagerV1);
delegate_noop!(State: ignore WpCursorShapeDeviceV1);
delegate_noop!(State: ignore ZwpPointerGesturesV1);
