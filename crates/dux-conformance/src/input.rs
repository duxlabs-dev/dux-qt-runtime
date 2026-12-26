//! Plays the `input` or `testKey` of a case, as record.py does with Qt. README.md there lists the steps.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_engine::{Atom, Obj, Value};
use dux_quick::{
    scene::{self, Scene},
    window,
};
use dux_scene::{Button, InputEvent, KeyEvent, Modifiers, Point, ScrollPhase, TouchPhase, WindowEvent, WindowHandler};

use crate::desktop::{Desktop, Headless};

const DELAY: Duration = Duration::from_millis(30);
const SHIFT: u32 = Modifiers::SHIFT.0;
const CONTROL: u32 = Modifiers::CONTROL.0;
const ALT: u32 = Modifiers::ALT.0;
const META: u32 = Modifiers::META.0;
const MODIFIERS: [(&str, u32); 5] =
    [("shift", SHIFT), ("ctrl", CONTROL), ("alt", ALT), ("meta", META), ("keypad", Modifiers::KEYPAD.0)];

pub struct Script {
    root: Obj,
    desktop: Rc<Desktop>,
    steps: std::vec::IntoIter<String>,
    /// Whether the case ends with the last step.
    ends: bool,
    /// `None` once it is over.
    next: Option<Instant>,
    clock: u64,
    /// Qt had the fingers in real time: only the waits take any, and the mouse's clock is long past.
    waited: u64,
    at: Point,
    touches: BTreeMap<u64, (TouchPhase, Point)>,
    keys: u32,
    /// The scale and the turn of a pinch until now.
    pinched: (f64, f64),
}

fn text(v: &Value) -> String {
    v.text().to_string()
}

impl Script {
    pub fn of(root: &Obj, desktop: &Rc<Desktop>) -> Self {
        let named = |name| root.ty().slot(Atom::new(name)).map(|s| root.get(s));
        let key = named("testKey").map(|k| text(&k)).filter(|k| !k.is_empty());
        let steps: Vec<String> = match named("input") {
            Some(Value::Js(r)) => root.engine().js().entries(&r).iter().map(|(_, v)| text(v)).collect(),
            Some(Value::Array(a)) => a.iter().map(text).collect(),
            _ => Vec::new(),
        };
        let ends = !steps.is_empty();
        let steps = if ends { steps } else { key.iter().map(|k| format!("key {k}")).collect() };
        Self {
            root: root.clone(),
            desktop: desktop.clone(),
            next: (!steps.is_empty()).then(|| Instant::now() + DELAY),
            steps: steps.into_iter(),
            ends,
            clock: 1000,
            waited: 1_000_000,
            at: Point::default(),
            touches: BTreeMap::new(),
            keys: 0,
            pinched: (1.0, 0.0),
        }
    }

    pub fn next_due(&self) -> Option<Instant> {
        self.next
    }

    /// Plays the next step when it is due. `true` after the last one.
    pub fn turn(&mut self) -> bool {
        if self.next.is_none_or(|t| t > Instant::now()) {
            return false;
        }
        let Some(step) = self.steps.next() else {
            self.next = None;
            return self.ends;
        };
        let words: Vec<&str> = step.split_whitespace().collect();
        let pause = self.play(words[0], &words[1..]);
        self.clock += 10;
        self.next = Some(Instant::now() + Duration::from_millis(pause));
        false
    }

    fn scene(&self) -> Option<Scene> {
        window::scene_of(&self.root)
    }

    fn window(&self) -> Option<Rc<Headless>> {
        self.desktop.window(self.scene()?.client().window()?.id())
    }

    fn handler(&self) -> Option<Rc<dyn WindowHandler>> {
        Some(self.window()?.handler.clone())
    }

    fn send(&self, e: InputEvent) {
        if let Some(h) = self.handler() {
            h.input(e);
        }
    }

    /// Keys go to the window with the keyboard.
    fn send_key(&self, e: InputEvent) {
        let all = scene::all(self.root.engine());
        let id = all.iter().find(|s| s.has_keyboard()).and_then(|s| Some(s.client().window()?.id()));
        match id.and_then(|id| self.desktop.window(id)) {
            Some(w) => drop(w.handler.input(e)),
            None => self.send(e),
        }
    }

    fn play(&mut self, what: &str, words: &[&str]) -> u64 {
        let number = |i: usize| words.get(i).and_then(|w| w.parse::<f64>().ok()).unwrap_or(0.0);
        match what {
            "move" => {
                let (at, _, modifiers) = self.split(words);
                self.at = at.unwrap_or(self.at);
                self.send(InputEvent::PointerMove { pos: self.at, modifiers, time_ms: self.clock });
            }
            "press" | "release" => self.button(what == "press", words),
            "click" => {
                self.button(true, words);
                self.clock += 10;
                self.button(false, words);
            }
            "leave" => self.send(InputEvent::PointerLeave),
            "wheel" => self.wheel(words),
            "touch" => self.touch(words),
            "pinch" => self.pinch(words),
            "key" => {
                self.key(true, words);
                self.key(false, words);
            }
            "keydown" | "keyup" => self.key(what == "keydown", words),
            "after" => self.clock += number(0) as u64,
            "wait" => {
                self.clock += number(0) as u64;
                self.waited += number(0) as u64;
                return number(0) as u64;
            }
            "call" => {
                if let Some(Err(e)) = self.root.engine().invoke(&self.root, words[0], &[]) {
                    self.root.engine().warn(&e);
                }
            }
            "cursor" => println!("cursor {}", self.window().map_or(0, |w| w.cursor.get().0)),
            "close" => {
                if let Some(h) = self.handler() {
                    h.event(WindowEvent::CloseRequested);
                }
            }
            "activate" => {
                if let Some(s) = self.scene() {
                    s.set_focused(words.first() != Some(&"false"));
                }
            }
            _ => panic!("no such step: {what}"),
        }
        0
    }

    fn split(&self, words: &[&str]) -> (Option<Point>, Button, Modifiers) {
        let (mut numbers, mut button, mut held) = (Vec::new(), Button::LEFT, self.keys);
        for w in words {
            match *w {
                "left" => button = Button::LEFT,
                "right" => button = Button::RIGHT,
                "middle" => button = Button::MIDDLE,
                "back" => button = Button::BACK,
                "forward" => button = Button::FORWARD,
                w => match w.parse::<f64>() {
                    Ok(n) => numbers.push(n),
                    Err(_) => held |= modifiers(w),
                },
            }
        }
        let at = (numbers.len() > 1).then(|| Point::new(numbers[0], numbers[1]));
        (at, button, Modifiers(held))
    }

    fn button(&mut self, down: bool, words: &[&str]) {
        let (at, button, modifiers) = self.split(words);
        self.at = at.unwrap_or(self.at);
        let (pos, time_ms) = (self.at, self.clock);
        self.send(if down {
            InputEvent::PointerPress { pos, button, modifiers, time_ms }
        } else {
            InputEvent::PointerRelease { pos, button, modifiers, time_ms }
        });
    }

    fn wheel(&mut self, words: &[&str]) {
        let phase = match words.last() {
            Some(&"begin") => ScrollPhase::Begin,
            Some(&"update") => ScrollPhase::Update,
            Some(&"end") => ScrollPhase::End,
            Some(&"momentum") => ScrollPhase::Momentum,
            _ => ScrollPhase::None,
        };
        let n: Vec<f64> = words.iter().filter_map(|w| w.parse().ok()).collect();
        let held: u32 = words.iter().map(|w| if w.parse::<f64>().is_ok() { 0 } else { modifiers(w) }).sum();
        self.at = Point::new(n[0], n[1]);
        self.send(InputEvent::Wheel {
            pos: self.at,
            angle: Point::new(n[2], n[3]),
            pixels: (n.len() > 5).then(|| Point::new(n[4], n[5])),
            inverted: words.contains(&"inverted"),
            phase,
            modifiers: Modifiers(held | self.keys),
            time_ms: self.clock,
        });
    }

    fn touch(&mut self, words: &[&str]) {
        let mut changes = self.touches.clone();
        changes.values_mut().for_each(|(phase, _)| *phase = TouchPhase::Update);
        for finger in words.chunks(4) {
            let id: u64 = finger[1].parse().expect("a touch has a number");
            let coordinate = |i: usize| finger.get(i).and_then(|w| w.parse().ok()).unwrap_or(0.0);
            let pos = Point::new(coordinate(2), coordinate(3));
            let phase = match finger[0] {
                "press" => TouchPhase::Begin,
                "move" => TouchPhase::Update,
                _ => TouchPhase::End,
            };
            changes.insert(id, (phase, pos));
        }
        for (id, (phase, pos)) in &changes {
            self.send(InputEvent::Touch { id: *id, phase: *phase, pos: *pos, pressure: 1.0, time_ms: self.waited });
        }
        changes.retain(|_, (phase, _)| *phase != TouchPhase::End);
        self.touches = changes;
        self.send(InputEvent::TouchFrame);
    }

    fn pinch(&mut self, words: &[&str]) {
        let number = |i: usize| words.get(i).and_then(|w| w.parse::<f64>().ok());
        let pos = Point::new(number(1).unwrap_or(0.0), number(2).unwrap_or(0.0));
        let phase = match words[0] {
            "begin" => TouchPhase::Begin,
            "update" => TouchPhase::Update,
            _ => TouchPhase::End,
        };
        let (scale, rotation) = if phase == TouchPhase::Begin { (1.0, 0.0) } else { self.pinched };
        self.pinched = (scale * number(3).unwrap_or(1.0), rotation + number(4).unwrap_or(0.0));
        let (scale, rotation) = self.pinched;
        self.send(InputEvent::Pinch { phase, pos, scale, rotation, time_ms: self.clock });
    }

    fn key(&self, down: bool, words: &[&str]) {
        let named = self.root.engine().native_type(&dux_engine::builtin::QT);
        let key = named
            .enum_values
            .get(&Atom::new(&format!("Key_{}", words[0])))
            .copied()
            .unwrap_or_else(|| panic!("no such key: {}", words[0])) as u32;
        let wanted = words.get(1).map_or(0, |w| modifiers(w));
        let held: Vec<(u32, u32)> = dux_test::HELD.into_iter().filter(|(m, _)| wanted & m != 0).collect();
        let send = |pressed, key, held: u32| {
            self.send_key(InputEvent::Key(KeyEvent {
                pressed,
                key,
                text: typed(key),
                modifiers: Modifiers(held),
                repeat: false,
                scan_code: 0,
                plain: 0,
                time_ms: self.clock,
            }));
        };
        if down {
            let mut now = 0;
            for (m, k) in &held {
                now |= m;
                send(true, *k, now);
            }
            send(true, key, wanted);
        } else {
            send(false, key, wanted);
            let mut now = wanted;
            for (m, k) in held.iter().rev() {
                now &= !m;
                send(false, *k, now);
            }
        }
    }
}

fn modifiers(word: &str) -> u32 {
    let one = |name| MODIFIERS.iter().find(|(n, _)| *n == name).map_or(0, |(_, m)| *m);
    word.split('+').map(one).sum()
}

fn typed(key: u32) -> String {
    match key {
        0x0100_0000 => "\u{1b}".into(),
        0x0100_0001 => "\t".into(),
        0x0100_0003 => "\u{8}".into(),
        0x0100_0004 | 0x0100_0005 => "\r".into(),
        _ => char::from_u32(key).map(|c| c.to_lowercase().collect()).unwrap_or_default(),
    }
}
