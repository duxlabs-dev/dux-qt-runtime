//! Qt easing curves, in QEasingCurve numeric order.
use std::f64::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Type {
    #[default]
    Linear,
    InQuad,
    OutQuad,
    InOutQuad,
    OutInQuad,
    InCubic,
    OutCubic,
    InOutCubic,
    OutInCubic,
    InQuart,
    OutQuart,
    InOutQuart,
    OutInQuart,
    InQuint,
    OutQuint,
    InOutQuint,
    OutInQuint,
    InSine,
    OutSine,
    InOutSine,
    OutInSine,
    InExpo,
    OutExpo,
    InOutExpo,
    OutInExpo,
    InCirc,
    OutCirc,
    InOutCirc,
    OutInCirc,
    InElastic,
    OutElastic,
    InOutElastic,
    OutInElastic,
    InBack,
    OutBack,
    InOutBack,
    OutInBack,
    InBounce,
    OutBounce,
    InOutBounce,
    OutInBounce,
    InCurve,
    OutCurve,
    SineCurve,
    CosineCurve,
    BezierSpline,
    TCBSpline,
}
impl Type {
    pub const ALL: [Self; 47] = [
        Self::Linear,
        Self::InQuad,
        Self::OutQuad,
        Self::InOutQuad,
        Self::OutInQuad,
        Self::InCubic,
        Self::OutCubic,
        Self::InOutCubic,
        Self::OutInCubic,
        Self::InQuart,
        Self::OutQuart,
        Self::InOutQuart,
        Self::OutInQuart,
        Self::InQuint,
        Self::OutQuint,
        Self::InOutQuint,
        Self::OutInQuint,
        Self::InSine,
        Self::OutSine,
        Self::InOutSine,
        Self::OutInSine,
        Self::InExpo,
        Self::OutExpo,
        Self::InOutExpo,
        Self::OutInExpo,
        Self::InCirc,
        Self::OutCirc,
        Self::InOutCirc,
        Self::OutInCirc,
        Self::InElastic,
        Self::OutElastic,
        Self::InOutElastic,
        Self::OutInElastic,
        Self::InBack,
        Self::OutBack,
        Self::InOutBack,
        Self::OutInBack,
        Self::InBounce,
        Self::OutBounce,
        Self::InOutBounce,
        Self::OutInBounce,
        Self::InCurve,
        Self::OutCurve,
        Self::SineCurve,
        Self::CosineCurve,
        Self::BezierSpline,
        Self::TCBSpline,
    ];
}

#[derive(Clone, Copy, Debug)]
pub struct Easing<'a> {
    pub kind: Type,
    pub amplitude: f64,
    pub overshoot: f64,
    pub period: f64,
    /// Absolute control points and endpoint per segment. Starts at (0,0).
    pub spline: &'a [[f64; 6]],
}
impl Default for Easing<'_> {
    fn default() -> Self {
        Self { kind: Type::Linear, amplitude: 1., overshoot: 1.70158, period: 0.3, spline: &[] }
    }
}
impl Easing<'_> {
    pub fn value(&self, t: f64) -> f64 {
        let t = t.clamp(0., 1.);
        match self.kind {
            Type::SineCurve => return (1. - (TAU * t).cos()) * 0.5,
            Type::CosineCurve => return if t == 0. || t == 1. { 0.5 } else { (1. + (TAU * t).sin()) * 0.5 },
            _ => {}
        }
        if t == 0. || t == 1. {
            return t;
        }
        let blend = |u: f64| u + ((1. - (PI * u).cos()) * 0.5 - u) * (1.3 - 2. * u).clamp(0., 1.);
        match self.kind {
            Type::Linear => return t,
            Type::InCurve => return blend(t),
            Type::OutCurve => return 1. - blend(1. - t),
            Type::BezierSpline | Type::TCBSpline => return bezier(self.spline, t),
            _ => {}
        }
        if self.kind == Type::InOutExpo && t >= 0.5 {
            return 0.50025 * (2. - (10. * (1. - 2. * t)).exp2());
        }
        let code = self.kind as u8 - 1;
        let family = code / 4;
        let mode = code % 4;
        let half = mode >= 2;
        let out = match mode {
            0 => false,
            1 => true,
            2 => t >= 0.5,
            _ => t < 0.5,
        };
        let x = if half { (t * 2.) % 1. } else { t };
        let u = if out { 1. - x } else { x };
        let mut value = match family {
            0..=3 => u.powi(i32::from(family) + 2),
            4 => 1. - (PI * u / 2.).cos(),
            5 => {
                if out {
                    1. - (1. - (10. * (u - 1.)).exp2()) * if mode == 2 { 1.0005 } else { 1.001 }
                } else if u == 0. {
                    0.
                } else {
                    (10. * (u - 1.)).exp2() - 0.001
                }
            }
            6 => 1. - (1. - u * u).sqrt(),
            7 => {
                let c = if mode == 3 { 0.5 } else { 1. };
                let a = self.amplitude.max(c);
                let p = if self.period > 0. { self.period } else { 0.3 };
                let phase = (c / a).asin();
                let v = if out { x } else { x - 1. };
                if x == 0. {
                    if out { 1. } else { 0. }
                } else {
                    -a / c * (10. * (u - 1.)).exp2() * (TAU * v / p - phase).sin()
                }
            }
            8 => {
                let s = self.overshoot * if mode == 2 { f64::from(1.525_f32) } else { 1. };
                u * u * ((1. + s) * u - s)
            }
            _ => {
                let v = 1. - u;
                let a = self.amplitude * if mode == 3 { 2. } else { 1. };
                if v < 1. / 2.75 {
                    1. - 7.5625 * v * v
                } else {
                    let (mid, offset) = if v < 2. / 2.75 {
                        (1.5, 0.25)
                    } else if v < 2.5 / 2.75 {
                        (2.25, 0.0625)
                    } else {
                        (2.625, 0.015625)
                    };
                    a * (offset - 7.5625 * (v - mid / 2.75).powi(2))
                }
            }
        };
        if out {
            value = 1. - value
        }
        if half { value * 0.5 + if t >= 0.5 { 0.5 } else { 0. } } else { value }
    }
}
/// Newton iteration with a maintained bracket for near-vertical tangents.
pub fn bezier(segments: &[[f64; 6]], x: f64) -> f64 {
    let i = segments.partition_point(|s| s[4] < x);
    let Some(&[a, b, c, d, e, f]) = segments.get(i) else { return x };
    let (x0, y0) = if i == 0 { (0., 0.) } else { (segments[i - 1][4], segments[i - 1][5]) };
    if x == e {
        return f;
    }
    let coeff = |start: f64, p: f64, q: f64, end: f64| {
        [end - start + 3. * (p - q), 3. * (q - 2. * p + start), 3. * (p - start), start]
    };
    let eval = |[a, b, c, d]: [f64; 4], u: f64| ((a * u + b) * u + c) * u + d;
    let xp = coeff(x0, a, c, e);
    let (mut lo, mut hi) = (0., 1.);
    let mut u = (x - x0) / (e - x0);
    for _ in 0..40 {
        let diff = eval(xp, u) - x;
        if diff.abs() < 1e-13 {
            break;
        }
        if diff < 0. {
            lo = u
        } else {
            hi = u
        }
        let next = u - diff / ((3. * xp[0] * u + 2. * xp[1]) * u + xp[2]);
        u = if next > lo && next < hi { next } else { (lo + hi) * 0.5 };
    }
    eval(coeff(y0, b, d, f), u)
}

#[test]
fn qt_curves() {
    let mut bad = vec![];
    for line in include_str!("../tests/data/easing.txt").lines() {
        let mut v = line.split_whitespace().map(|s| s.parse::<f64>().unwrap());
        let kind = Type::ALL[v.next().unwrap() as usize];
        let mut spline = [[0.; 6]; 3];
        tcb(
            &[(0., 0.), (0.3, 0.5), (0.5, 0.4), (1., 1.)].map(|(x, y)| Knot {
                point: dux_scene::Point::new(x, y),
                tension: 0.2,
                continuity: 0.3,
                bias: 0.4,
            }),
            &mut spline,
        );
        let q = Easing {
            kind,
            amplitude: v.next().unwrap(),
            overshoot: v.next().unwrap(),
            period: v.next().unwrap(),
            spline: if kind == Type::TCBSpline {
                &spline
            } else {
                &[[0.1, 0.45, 0.2, 0.8, 0.5, 0.5], [0.8, 0.1, 0.9, 0.7, 1., 1.]]
            },
        };
        for (i, y) in v.enumerate() {
            let x = i as f64 / 16.;
            let got = q.value(x);
            if (got - y).abs() > if matches!(kind, Type::BezierSpline | Type::TCBSpline) { 2e-4 } else { 1e-10 } {
                bad.push((kind, x, got, y));
                break;
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// A Kochanek–Bartels knot. Convert to cubic segments once, before sampling.
#[derive(Clone, Copy, Debug, Default)]
pub struct Knot {
    pub point: dux_scene::Point,
    pub tension: f64,
    pub continuity: f64,
    pub bias: f64,
}
pub fn tcb(knots: &[Knot], out: &mut [[f64; 6]]) {
    assert_eq!(out.len(), knots.len().saturating_sub(1));
    let tangent = |i: usize, dir: f64, x: bool| {
        let p = |j: usize| if x { knots[j].point.x } else { knots[j].point.y };
        let k = knots[i];
        let scale = (1. - k.tension) / 3.;
        if i == 0 {
            return scale * (1. - k.continuity) * (p(1) - p(0));
        }
        if i + 1 == knots.len() {
            return scale * (1. - k.continuity) * (p(i) - p(i - 1));
        }
        let c = dir * k.continuity;
        scale * 0.5 * ((1. + c) * (1. + k.bias) * (p(i) - p(i - 1)) + (1. - c) * (1. - k.bias) * (p(i + 1) - p(i)))
    };
    for (i, segment) in out.iter_mut().enumerate() {
        let a = knots[i].point;
        let b = knots[i + 1].point;
        *segment = [
            a.x + tangent(i, 1., true),
            a.y + tangent(i, 1., false),
            b.x - tangent(i + 1, -1., true),
            b.y - tangent(i + 1, -1., false),
            b.x,
            b.y,
        ];
    }
}
