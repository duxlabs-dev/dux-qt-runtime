//! Motion in seconds and units per second.
use dux_scene::{Color, Rect};
pub fn number(a: f64, b: f64, t: f64) -> f64 {
    if t == 1. { b } else { a + (b - a) * t }
}
pub fn vector<const N: usize>(a: [f64; N], b: [f64; N], t: f64) -> [f64; N] {
    std::array::from_fn(|i| number(a[i], b[i], t))
}
pub fn rect(a: Rect, b: Rect, t: f64) -> Rect {
    let [x, y, w, h] = vector([a.x, a.y, a.w, a.h], [b.x, b.y, b.w, b.h], t);
    Rect::new(x, y, w, h)
}
pub fn color(a: Color, b: Color, t: f64) -> Color {
    let channel = |x: f32, y: f32| number((x * 255.).round().into(), (y * 255.).round().into(), t) as u8;
    Color::from_u8(channel(a.r, b.r), channel(a.g, b.g), channel(a.b, b.b), channel(a.a, b.a))
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rotation {
    Numerical,
    Shortest,
    Clockwise,
    Counterclockwise,
}
fn shortest(d: f64, m: f64) -> f64 {
    let d = d % m;
    if d.abs() > m * 0.5 { d - d.signum() * m } else { d }
}
pub fn rotation(a: f64, b: f64, t: f64, mode: Rotation) -> f64 {
    if t == 1. {
        return b;
    }
    let d = b - a;
    a + t * match mode {
        Rotation::Shortest => shortest(d, 360.),
        Rotation::Clockwise if d < 0. => d.rem_euclid(360.),
        Rotation::Counterclockwise if d > 0. => -(-d).rem_euclid(360.),
        _ => d,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub spring: f64,
    pub damping: f64,
    pub mass: f64,
    pub modulus: f64,
    pub epsilon: f64,
    /// Maximum speed. Zero removes the cap.
    pub velocity: f64,
}
impl Default for Spring {
    fn default() -> Self {
        Self { spring: 0., damping: 0., mass: 1., modulus: 0., epsilon: 0.01, velocity: 0. }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct SpringState {
    pub value: f64,
    pub velocity: f64,
    remainder_ms: u32,
}
impl SpringState {
    pub fn new(value: f64) -> Self {
        Self { value, ..Default::default() }
    }
    /// Returns true at rest. SpringAnimation integrates in 16 ms quanta.
    pub fn advance(&mut self, p: Spring, target: f64, ms: u32) -> bool {
        let wrap = |x: f64| if p.modulus > 0. { x.rem_euclid(p.modulus) } else { x };
        let target = wrap(target);
        let delta = |x: f64| if p.modulus > 0. { shortest(target - x, p.modulus) } else { target - x };
        let mut done = false;
        if p.spring == 0. {
            let d = delta(self.value);
            let step = p.velocity * ms as f64 / 1000.;
            done = p.velocity <= 0. || d.abs() <= step;
            if !done {
                self.value = wrap(self.value + step * d.signum())
            }
        } else {
            let ms = self.remainder_ms.saturating_add(ms);
            self.remainder_ms = ms % 16;
            for _ in 0..ms / 16 {
                let d = delta(self.value);
                let mass = p.mass.max(0.000001);
                self.velocity = self.velocity + p.spring * d / mass - p.damping * self.velocity / mass;
                if p.velocity > 0. {
                    self.velocity = self.velocity.clamp(-p.velocity, p.velocity)
                }
                self.value = wrap(self.value + 0.016 * self.velocity);
                if self.velocity.abs() < p.epsilon && d.abs() < p.epsilon {
                    done = true;
                    break;
                }
            }
        }
        if done {
            *self = Self::new(target)
        }
        done
    }
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ReversingMode {
    #[default]
    Eased,
    Immediate,
    Sync,
}
#[derive(Clone, Copy, Debug)]
pub struct Smoothed {
    pub velocity: f64,
    pub duration_ms: i32,
    pub maximum_easing_time_ms: i32,
    pub reversing_mode: ReversingMode,
}
impl Default for Smoothed {
    fn default() -> Self {
        Self { velocity: 200., duration_ms: -1, maximum_easing_time_ms: -1, reversing_mode: ReversingMode::Eased }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct SmoothState {
    pub value: f64,
    pub velocity: f64,
    start: f64,
    target: f64,
    time: f64,
    duration: f64,
    initial: f64,
    peak: f64,
    rise: f64,
    fall: f64,
}
impl SmoothState {
    pub fn new(value: f64) -> Self {
        Self { value, start: value, target: value, ..Self::default() }
    }
    pub fn target(&self) -> f64 {
        self.target
    }
    pub fn retarget(&mut self, p: Smoothed, target: f64) {
        let d = target - self.value;
        let mut duration = if p.velocity > 0. { d.abs() / p.velocity } else { f64::INFINITY };
        if p.duration_ms >= 0 {
            duration = duration.min(p.duration_ms as f64 / 1000.)
        }
        let reverse = d * self.velocity < 0.;
        if d == 0. || duration <= 0. || !duration.is_finite() || (reverse && p.reversing_mode == ReversingMode::Sync) {
            *self = Self::new(target);
            return;
        }
        if reverse && p.reversing_mode == ReversingMode::Immediate {
            self.velocity = 0.
        }
        self.start = self.value;
        self.time = 0.;
        self.target = target;
        self.duration = duration;
        let v = self.velocity;
        self.initial = v;
        // Integrate a trapezoid of velocities. Without a plateau the two
        // accelerations have equal magnitude and opposite signs.
        let ease = p.maximum_easing_time_ms as f64 / 1000.;
        if ease == 0. {
            self.peak = p.velocity * d.signum();
            self.rise = 0.;
            self.fall = 0.;
        } else if ease > 0. && ease < duration {
            self.rise = ease * 0.5;
            self.fall = self.rise;
            self.peak = (d - v * self.rise * 0.5) / (duration - self.rise);
        } else {
            let k = 2. * d - v * duration;
            let accel = (k + k.hypot(v * duration).copysign(d)) / duration.powi(2);
            self.peak = (v + accel * duration) * 0.5;
            self.fall = self.peak / accel;
            self.rise = duration - self.fall;
        }
    }
    pub fn advance(&mut self, ms: u32) -> bool {
        self.time += ms as f64 / 1000.;
        let t = self.time;
        let left = self.duration - t;
        if left <= 0. {
            *self = Self::new(self.target);
            return true;
        }
        if t < self.rise {
            self.velocity = number(self.initial, self.peak, t / self.rise);
            self.value = self.start + (self.velocity + self.initial) * 0.5 * t;
        } else if left < self.fall {
            self.velocity = self.peak * left / self.fall;
            self.value = self.target - self.velocity * left * 0.5;
        } else {
            self.velocity = self.peak;
            self.value = self.start + (self.initial - self.peak) * 0.5 * self.rise + self.peak * t;
        }
        false
    }
}
#[test]
fn qt_motion() {
    for row in include_str!("../tests/data/motion.txt").lines() {
        let mut words = row.split_whitespace();
        let kind = words.next().unwrap();
        let mut n = || words.next().unwrap().parse::<f64>().unwrap();
        let mut s = SpringState::default();
        let mut m = SmoothState::default();
        let mut p = Spring::default();
        let mut target = 0.;
        let mut smooth = Smoothed::default();
        match kind {
            "spring" => {
                p = Spring { spring: n(), damping: n(), mass: n(), modulus: n(), velocity: n(), ..p };
                s.value = n();
                target = n();
            }
            "smooth" => {
                smooth.velocity = n();
                smooth.duration_ms = n() as i32;
                smooth.maximum_easing_time_ms = n() as i32;
                m.retarget(smooth, 40.)
            }
            "reverse" => {
                smooth.velocity = 100.;
                smooth.reversing_mode = match words.next().unwrap() {
                    "Sync" => ReversingMode::Sync,
                    "Immediate" => ReversingMode::Immediate,
                    _ => ReversingMode::Eased,
                };
                m.retarget(smooth, 40.);
            }
            "rotation" => {
                let mode = match words.next().unwrap() {
                    "Shortest" => Rotation::Shortest,
                    "Clockwise" => Rotation::Clockwise,
                    "Counterclockwise" => Rotation::Counterclockwise,
                    _ => Rotation::Numerical,
                };
                let mut n = || words.next().unwrap().parse().unwrap();
                assert_eq!(rotation(n(), n(), n(), mode), n());
                continue;
            }
            "values" => {
                let t = n();
                let c = color(Color::from_u8(255, 0, 0, 255), Color::from_u8(0, 0, 255, 128), t);
                for v in [c.r, c.g, c.b, c.a] {
                    assert!((v as f64 - n()).abs() < 1e-6)
                }
                assert_eq!(
                    rect(Rect::new(1., 2., 4., 6.), Rect::new(3., 5., 7., 8.), t),
                    Rect::new(n(), n(), n(), n())
                );
                assert_eq!(vector([1., 2., 3.], [3., 5., 7.], t), [n(), n(), n()]);
                continue;
            }
            _ => unreachable!(),
        }
        let mut prev = 0;
        for (i, x) in words.enumerate() {
            let (t, y) = x.split_once(':').unwrap();
            let t = t.parse::<u32>().unwrap();
            let dt = t - prev;
            prev = t;
            let value = if kind == "spring" {
                s.advance(p, target, dt);
                s.value
            } else {
                m.advance(dt);
                if kind == "reverse" && i == 5 {
                    m.retarget(smooth, -20.)
                }
                m.value
            };
            assert!((value - y.parse::<f64>().unwrap()).abs() < 1e-7, "{x} got {value}: {row}");
        }
    }
}
