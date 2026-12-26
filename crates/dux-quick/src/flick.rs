//! One axis per Flickable. Coordinates are content offsets, so moving a
//! pointer down decreases contentY. The caller handles press delay and grabs.
use crate::easing::{Easing, Type};
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub min: f64,
    pub max: f64,
}
impl Bounds {
    pub fn clamp(self, x: f64) -> f64 {
        // A NaN margin leaves that edge unordered. Test each side
        // independently, preserving the offset at an unordered edge.
        let max = self.max.max(self.min);
        if x < self.min {
            self.min
        } else if x > max {
            max
        } else {
            x
        }
    }
    pub fn overshoot(self, x: f64) -> f64 {
        x - self.clamp(x)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Physics {
    pub bounds: Bounds,
    pub viewport: f64,
    pub deceleration: f64,
    pub maximum_velocity: f64,
    pub drag_threshold: f64,
    pub drag_over_bounds: bool,
    pub overshoot_bounds: bool,
    pub synchronous_drag: bool,
}
impl Default for Physics {
    fn default() -> Self {
        Self {
            bounds: Bounds { min: 0., max: 0. },
            viewport: 0.,
            deceleration: 1500.,
            maximum_velocity: 2500.,
            drag_threshold: 10.,
            drag_over_bounds: true,
            overshoot_bounds: true,
            synchronous_drag: false,
        }
    }
}
const WHEEL_LINES: f64 = 3.;
impl Physics {
    /// Where a turn of the wheel leads from `offset`, bounds aside. One detent is 120 eighths of a degree.
    pub fn turned(offset: f64, angle_delta: f64) -> f64 {
        offset - angle_delta / 120. * WHEEL_LINES * 24.
    }
}
#[derive(Clone, Copy, Debug, Default)]
enum Phase {
    #[default]
    Idle,
    Pressed {
        pointer: f64,
        crossed: bool,
    },
    Drag {
        pointer: f64,
    },
    Glide {
        speed: f64,
        accel: f64,
        ms: u32,
        over: bool,
        /// Where it has to stop. Others stop at a whole pixel.
        to: Option<f64>,
    },
    Return {
        to: f64,
    },
    Wheel {
        to: f64,
    },
}

/// Slower releases don't flick, nor do those near the press.
const MINIMUM_VELOCITY: f64 = 75.;
const MINIMUM_TRAVEL: f64 = 15.;
const WHEEL_MS: f64 = 300.;
/// How far two fingers can push content beyond an end, and how hard that is.
const OVERSHOOT: f64 = 150.;
const OVERSHOOT_FRICTION: f64 = 8.;

#[derive(Clone, Copy, Debug, Default)]
pub struct Flick {
    pub offset: f64,
    pub velocity: f64,
    origin: f64,
    elapsed: u32,
    phase: Phase,
    push: Option<Push>,
}

/// Two fingers scroll, from where the content was when they began.
#[derive(Clone, Copy, Debug)]
struct Push {
    from: f64,
    grabbed: bool,
    /// How far they were once the content followed.
    start: Option<f64>,
    /// The fastest they were since they turned, slowed down for what is beyond an end.
    speed: f64,
}
impl Flick {
    pub fn new(offset: f64) -> Self {
        Self { offset, ..Default::default() }
    }
    pub fn dragging(&self) -> bool {
        matches!(self.phase, Phase::Drag { .. })
    }
    /// The pointer went past the threshold: from the next move on it drags.
    pub fn crossed(&self) -> bool {
        matches!(self.phase, Phase::Pressed { crossed: true, .. })
    }
    /// Has to go past the threshold once more.
    pub fn hold_back(&mut self) {
        if let Phase::Pressed { crossed, .. } = &mut self.phase {
            *crossed = false;
        }
    }
    /// On its way without a pointer.
    pub fn moving(&self) -> bool {
        matches!(self.phase, Phase::Glide { .. } | Phase::Return { .. } | Phase::Wheel { .. })
    }
    pub fn gliding(&self) -> bool {
        matches!(self.phase, Phase::Glide { .. })
    }
    /// By the wheel.
    pub fn turning(&self) -> bool {
        matches!(self.phase, Phase::Wheel { .. })
    }
    pub fn stop(&mut self) {
        self.phase = Phase::Idle;
        self.velocity = 0.;
    }
    pub fn press(&mut self, pointer: f64) {
        self.phase = Phase::Pressed { pointer, crossed: false };
        self.origin = self.offset;
        self.velocity = 0.;
    }
    pub fn drag(&mut self, p: Physics, at: f64, dt_ms: u32) {
        if let Phase::Pressed { pointer, crossed } = self.phase {
            if !crossed {
                let stuck = !p.drag_over_bounds && p.bounds.clamp(self.origin + pointer - at) == self.offset;
                self.phase = Phase::Pressed { pointer, crossed: !stuck && (at - pointer).abs() > p.drag_threshold };
                return;
            }
            self.phase = Phase::Drag { pointer: if p.synchronous_drag { pointer } else { at } };
        }
        if let Phase::Drag { pointer } = self.phase {
            let wanted = self.origin + pointer - at;
            self.update(
                p.bounds.clamp(wanted) + if p.drag_over_bounds { 0.5 * p.bounds.overshoot(wanted) } else { 0. },
                dt_ms,
            );
        }
    }
    fn update(&mut self, x: f64, ms: u32) {
        if ms != 0 {
            self.velocity = (x - self.offset) * 1000. / ms as f64
        }
        self.offset = x;
    }
    /// The pointer lets go with the content at `velocity`, `travel` away from where it was pressed.
    /// `snap` gives the resting place for a projected one.
    pub fn release(&mut self, p: Physics, velocity: f64, travel: f64, snap: impl Fn(f64) -> Option<f64>) {
        let dragged = self.dragging();
        let flicks = dragged && velocity.abs() >= MINIMUM_VELOCITY && travel.abs() > MINIMUM_TRAVEL;
        let inside = p.bounds.overshoot(self.offset) == 0.;
        let velocity = if flicks { velocity } else { 0. };
        let projected = self.offset + velocity * velocity.abs() / (2. * p.deceleration.max(0.001));
        match snap(projected).filter(|_| dragged && inside) {
            Some(to) => self.glide_to(velocity, to),
            None if flicks && inside => self.flick(p, -velocity),
            None => self.return_to_bounds(p),
        }
    }
    fn glide_to(&mut self, velocity: f64, to: f64) {
        let distance = to - self.offset;
        if distance * velocity > 0. {
            self.glide(velocity, velocity * velocity / (2. * distance.abs()), false, Some(to));
        } else {
            self.settle(to);
        }
    }
    /// `flickTo()`: as fast as it takes to come to rest there.
    pub fn flick_to(&mut self, p: Physics, to: f64) {
        let distance = to - self.offset;
        let speed = (2. * p.deceleration.max(0.001) * distance.abs()).sqrt().min(p.maximum_velocity.abs());
        self.glide_to(speed * distance.signum(), to);
    }
    /// Goes there without momentum.
    pub fn settle(&mut self, to: f64) {
        self.elapsed = 0;
        self.origin = self.offset;
        self.velocity = 0.;
        self.phase = if to == self.offset { Phase::Idle } else { Phase::Return { to } };
    }
    pub fn return_to_bounds(&mut self, p: Physics) {
        self.settle(p.bounds.clamp(self.offset));
    }
    /// Qt's flick() accepts a velocity in pointer coordinates.
    pub fn flick(&mut self, p: Physics, pointer_velocity: f64) {
        let speed = -pointer_velocity.signum() * pointer_velocity.abs().min(p.maximum_velocity.abs());
        let distance = (speed * speed / (2. * p.deceleration.max(0.001))).round();
        if distance == 0. {
            self.return_to_bounds(p);
            return;
        }
        self.glide(speed, speed * speed / (2. * distance), false, None);
    }
    fn glide(&mut self, speed: f64, accel: f64, over: bool, to: Option<f64>) {
        self.origin = self.offset;
        self.elapsed = 0;
        self.velocity = speed;
        self.phase = Phase::Glide { speed, accel, ms: (1000. * speed.abs() / accel) as u32, over, to };
    }
    /// Advance one scene frame. Crossing a bound starts a second, faster
    /// deceleration using the actual displacement in that frame.
    pub fn advance(&mut self, p: Physics, delta_ms: u32) {
        self.elapsed = self.elapsed.saturating_add(delta_ms);
        if let Phase::Glide { speed, accel, ms, over, to } = self.phase {
            let t = self.elapsed.min(ms) as f64 * 0.001;
            self.update(self.origin + speed * t - speed.signum() * accel * t * t * 0.5, delta_ms);
            let extra = p.bounds.overshoot(self.offset);
            if extra != 0. && !p.overshoot_bounds {
                self.offset = p.bounds.clamp(self.offset);
                self.return_to_bounds(p);
                return;
            }
            if extra != 0. && !over && self.elapsed < ms {
                let room = (p.viewport * 0.75).min(150.) - extra.abs();
                if room > 0. {
                    let accel = (p.deceleration * 8.).max(self.velocity.powi(2) / (2. * room));
                    self.glide(self.velocity, accel, true, None);
                    return;
                }
            } else if self.elapsed < ms {
                return;
            }
            let remaining = self.elapsed.saturating_sub(ms);
            if extra == 0. {
                self.offset = to.unwrap_or(self.offset.round())
            }
            self.return_to_bounds(p);
            self.elapsed = remaining;
        }
        if let Phase::Wheel { to } = self.phase {
            let t = (self.elapsed as f64 / WHEEL_MS).min(1.);
            let progress = Easing { kind: Type::OutExpo, ..Default::default() }.value(t);
            self.update(self.origin + (to - self.origin) * progress, delta_ms);
            if t == 1. {
                self.offset = to.round();
                self.stop();
            }
        }
        if let Phase::Return { to } = self.phase {
            let ms = self.elapsed as f64;
            let progress = if ms < 100. {
                0.5 * (ms / 100.).powi(2)
            } else {
                0.5 + 0.5 * Easing { kind: Type::OutExpo, ..Default::default() }.value((ms - 100.) / 300.)
            };
            self.update(self.origin + (to - self.origin) * progress, delta_ms);
            if self.elapsed >= 400 {
                self.offset = to;
                self.stop();
            }
        }
    }
    /// Terminal wheel offset.
    pub fn wheel_target(&self, p: Physics, angle_delta: f64) -> f64 {
        p.bounds.clamp(Physics::turned(self.offset, angle_delta))
    }
    /// Scrolls by a turn of the wheel. `false` at the bound.
    pub fn wheel(&mut self, p: Physics, angle_delta: f64) -> bool {
        let to = self.wheel_target(p, angle_delta);
        if to == self.offset {
            return false;
        }
        (self.origin, self.elapsed, self.phase) = (self.offset, 0, Phase::Wheel { to });
        true
    }
    pub fn begin_pixels(&mut self) {
        self.push = None;
        self.stop();
    }
    /// `total` is how far two fingers scrolled since they began, in logical pixels, with what went beyond an end, and
    /// `speed` how fast they are, but for momentum. The first update grabs and the second starts, not counting those that
    /// push outwards at an end that holds. Returns whether they drag.
    pub fn pixels(&mut self, p: Physics, total: f64, speed: Option<f64>) -> bool {
        let push = self.push.get_or_insert(Push { from: self.offset, grabbed: false, start: None, speed: 0. });
        if let Some(now) = speed.map(|v| v / OVERSHOOT_FRICTION)
            && (now * push.speed < 0. || now.abs() > push.speed.abs())
        {
            push.speed = now;
        }
        let outwards = p.bounds.clamp(push.from - total) == push.from && total != 0.0 && !p.drag_over_bounds;
        if outwards && self.offset == push.from || !std::mem::replace(&mut push.grabbed, true) {
            return false;
        }
        let to = push.from + *push.start.get_or_insert(total) - total;
        let (inside, beyond) = (p.bounds.clamp(to), p.bounds.overshoot(to));
        if beyond == 0. || !p.drag_over_bounds {
            self.update(inside, 0);
            return true;
        }
        if speed.is_none() && (self.offset - inside) * beyond >= 0. {
            if !self.moving() {
                self.return_to_bounds(p);
            }
            return true;
        }
        let far = beyond.abs() * push.speed * -beyond.signum() / p.maximum_velocity / OVERSHOOT_FRICTION;
        let eased = OVERSHOOT * (far / OVERSHOOT).atan();
        self.update(inside + eased * beyond.signum(), 0);
        true
    }
}

#[test]
fn qt_flick() {
    let p = Physics { bounds: Bounds { min: 0., max: 2800. }, viewport: 200., ..Default::default() };
    let mut f = Flick::new(500.);
    let mut prev = 0;
    let mut total = 0.;
    for row in include_str!("../tests/data/flick.txt").lines() {
        let mut w = row.split_whitespace();
        let key = w.next().unwrap();
        let mut n = || w.next().unwrap().parse::<f64>().unwrap();
        match key {
            "defaults" => {
                assert_eq!([p.maximum_velocity, p.deceleration, p.drag_threshold, WHEEL_LINES], [n(), n(), n(), n()])
            }
            "wheel" => assert_eq!(f.wheel_target(p, n()) - f.offset, n()),
            "pixel" => {
                let old = f.offset;
                total += n();
                f.pixels(p, total, Some(0.));
                assert_eq!(f.offset - old, n())
            }
            "drag" => {
                let start = n();
                let delta = n();
                if delta == 2. {
                    f = Flick::new(start);
                    f.press(0.)
                }
                f.drag(p, delta, 5);
                assert_eq!(f.dragging(), n() == 1.);
                assert_eq!(f.offset, n());
            }
            "motion" => {
                let start = n();
                let speed = n();
                let time = n() as u32;
                if time <= prev || prev == 0 {
                    prev = 0;
                    f = Flick::new(start);
                    f.flick(p, speed)
                }
                f.advance(p, time - prev);
                prev = time;
                assert!((f.offset - n()).abs() < 1e-6, "{row} got {}", f.offset);
            }
            _ => panic!("{row}"),
        }
    }
}
