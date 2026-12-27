//! Small frames and their pixels.
#![allow(dead_code)]

use std::rc::Rc;
use std::sync::{Mutex, MutexGuard};

use dux_rune::Offscreen;
use dux_scene::*;

/// One device at a time: the machine is shared.
pub fn lock() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug)]
pub struct Shot(pub Pixels);

impl Shot {
    pub fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y * self.0.width + x) as usize * 4;
        self.0.rgba[i..i + 4].try_into().unwrap()
    }

    #[track_caller]
    pub fn is(&self, x: u32, y: u32, want: u32, within: u8) {
        let got = self.at(x, y);
        let want = [(want >> 16) as u8, (want >> 8) as u8, want as u8, 255];
        assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= within), "at {x},{y}: {got:02x?}, not {want:02x?}");
    }
}

pub fn shoot(size: (f64, f64), scale: f64, cmds: Vec<Cmd>) -> Shot {
    Shot(render(size, scale, cmds).unwrap())
}

pub fn try_shoot(size: (f64, f64), cmds: Vec<Cmd>) -> Result<Shot, String> {
    render(size, 1.0, cmds).map(Shot)
}

fn render(size: (f64, f64), scale: f64, cmds: Vec<Cmd>) -> Result<Pixels, String> {
    let frame = Frame { list: Rc::new(DisplayList { cmds }), size: Size::new(size.0, size.1), clear: Color::BLACK };
    Offscreen::default().render(&frame, scale)
}

pub fn hex(argb: u32) -> Color {
    Color::from_argb(argb)
}

pub fn rect(x: f64, y: f64, w: f64, h: f64, color: u32) -> RectCmd {
    RectCmd {
        rect: Rect::new(x, y, w, h),
        radii: [0.0; 4],
        fill: Paint::Solid(hex(color)),
        border: 0.0,
        border_color: Color::BLACK,
        antialias: false,
    }
}

pub fn rounded(x: f64, y: f64, w: f64, h: f64, color: u32, r: f64) -> RectCmd {
    RectCmd { radii: [r; 4], antialias: true, ..rect(x, y, w, h, color) }
}

pub fn save(transform: Affine, opacity: f32) -> Cmd {
    Cmd::Save { transform, opacity }
}

pub fn stops(s: &[(f32, u32)]) -> Stops {
    Stops(s.iter().map(|(o, c)| (*o, hex(*c))).collect())
}

pub fn clip(x: f64, y: f64, w: f64, h: f64, r: f64) -> Cmd {
    Cmd::PushClip(Clip { rect: Rect::new(x, y, w, h), radii: [r; 4] })
}

/// `rotate` about the middle of a box.
pub fn turn(degrees: f64, cx: f64, cy: f64) -> Affine {
    Affine::translate(cx, cy).then_inner(Affine::rotate(degrees)).then_inner(Affine::translate(-cx, -cy))
}
