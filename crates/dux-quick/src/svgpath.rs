//! SVG path data and Qt ShapePath elements. Coordinates use positive y down.
use dux_scene::{Path, PathEl, Point, Rect, Size};
use std::f64::consts::{FRAC_PI_2, TAU};
fn add(p: Point, q: Point) -> Point {
    Point::new(p.x + q.x, p.y + q.y)
}
fn sub(p: Point, q: Point) -> Point {
    Point::new(p.x - q.x, p.y - q.y)
}
fn mul(p: Point, v: f64) -> Point {
    Point::new(p.x * v, p.y * v)
}
fn lerp(p: Point, q: Point, t: f64) -> Point {
    add(p, mul(sub(q, p), t))
}
fn dist(p: Point, q: Point) -> f64 {
    (p.x - q.x).hypot(p.y - q.y)
}
#[derive(Clone, Copy, Debug)]
pub struct Arc {
    pub radii: Size,
    pub rotation: f64,
    pub large: bool,
    pub clockwise: bool,
}
#[derive(Debug, Clone, Copy)]
pub enum Element<'a> {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Arc(Arc, Point),
    AngleArc {
        center: Point,
        radii: Size,
        start: f64,
        sweep: f64,
        move_to_start: bool,
    },
    Polyline(&'a [Point]),
    /// Top-left, top-right, bottom-right, bottom-left.
    Rectangle {
        rect: Rect,
        radii: [f64; 4],
        bevel: [bool; 4],
    },
    Close,
}
#[derive(Default, Clone, Copy, Debug)]
pub struct Relative {
    pub x: bool,
    pub y: bool,
}
impl Relative {
    pub const BOTH: Self = Self { x: true, y: true };
}
#[derive(Default)]
pub struct Builder {
    pub path: Path,
    current: Point,
    start: Point,
}
impl Builder {
    pub fn current(&self) -> Point {
        self.current
    }
    pub fn clear(&mut self) {
        self.path.0.clear();
        self.current = Point::default();
        self.start = self.current
    }
    fn push(&mut self, e: PathEl) {
        self.current = match e {
            PathEl::Move(p) => {
                self.start = p;
                p
            }
            PathEl::Line(p) | PathEl::Quad(_, p) | PathEl::Cubic(_, _, p) => p,
            PathEl::Close => self.start,
        };
        self.path.0.push(e)
    }
    /// Relative endpoints and controls share the previous endpoint as origin.
    pub fn append(&mut self, element: Element<'_>, relative: Relative) {
        use Element::*;
        let offset =
            Point::new(if relative.x { self.current.x } else { 0. }, if relative.y { self.current.y } else { 0. });
        let resolve = |p| add(offset, p);
        match element {
            Move(p) => self.push(PathEl::Move(resolve(p))),
            Line(p) => self.push(PathEl::Line(resolve(p))),
            Quad(c, p) => self.push(PathEl::Quad(resolve(c), resolve(p))),
            Cubic(a, b, p) => self.push(PathEl::Cubic(resolve(a), resolve(b), resolve(p))),
            Close => self.push(PathEl::Close),
            Polyline(points) => {
                for (i, &p) in points.iter().enumerate() {
                    self.push(if i == 0 { PathEl::Move(resolve(p)) } else { PathEl::Line(resolve(p)) })
                }
            }
            Rectangle { rect, radii, bevel } => self.rectangle(rect.translate(offset.x, offset.y), radii, bevel),
            Arc(arc, p) => self.arc(arc, resolve(p)),
            AngleArc { center, radii, start, sweep, move_to_start } => {
                let center = resolve(center);
                let start = start.to_radians();
                let first = add(center, Point::new(radii.w * start.cos(), radii.h * start.sin()));
                self.push(if move_to_start { PathEl::Move(first) } else { PathEl::Line(first) });
                self.ellipse(center, radii, 0., start, sweep.clamp(-360., 360.).to_radians());
            }
        }
    }
    fn rectangle(&mut self, r: Rect, radii: [f64; 4], bevel: [bool; 4]) {
        let [tl, tr, br, bl] = radii.map(|v| v.clamp(0., r.w.min(r.h).max(0.) / 2.));
        self.push(PathEl::Move(Point::new(r.x + tl, r.y)));
        for (corner, start, end, cut) in [
            (Point::new(r.right(), r.y), Point::new(-tr, 0.), Point::new(0., tr), bevel[1]),
            (Point::new(r.right(), r.bottom()), Point::new(0., -br), Point::new(-br, 0.), bevel[2]),
            (Point::new(r.x, r.bottom()), Point::new(bl, 0.), Point::new(0., -bl), bevel[3]),
            (Point::new(r.x, r.y), Point::new(0., tl), Point::new(tl, 0.), bevel[0]),
        ] {
            let a = add(corner, start);
            let b = add(corner, end);
            self.push(PathEl::Line(a));
            if a != b {
                if cut {
                    self.push(PathEl::Line(b))
                } else {
                    let k = 0.5522847498;
                    self.push(PathEl::Cubic(lerp(a, corner, k), lerp(b, corner, k), b))
                }
            }
        }
        self.push(PathEl::Close)
    }
    // Transform the endpoints to a unit circle, then choose the center
    // on the requested side of the chord (SVG implementation notes).
    fn arc(&mut self, arc: Arc, end: Point) {
        if self.current == end {
            return;
        }
        let mut r = Size::new(arc.radii.w.abs(), arc.radii.h.abs());
        if r.is_empty() {
            self.push(PathEl::Line(end));
            return;
        }
        let angle = arc.rotation.to_radians();
        let (s, c) = angle.sin_cos();
        let d = mul(sub(self.current, end), 0.5);
        let mut u = Point::new((c * d.x + s * d.y) / r.w, (c * d.y - s * d.x) / r.h);
        let norm = u.x.hypot(u.y);
        if norm > 1. {
            r.w *= norm;
            r.h *= norm;
            u = mul(u, 1. / norm)
        }
        let factor =
            ((1. / (u.x * u.x + u.y * u.y) - 1.).max(0.)).sqrt() * if arc.large == arc.clockwise { -1. } else { 1. };
        let v = Point::new(factor * u.y, -factor * u.x);
        let center =
            add(lerp(self.current, end, 0.5), Point::new(c * r.w * v.x - s * r.h * v.y, s * r.w * v.x + c * r.h * v.y));
        let start = (u.y - v.y).atan2(u.x - v.x);
        let mut sweep = (-u.y - v.y).atan2(-u.x - v.x) - start;
        if arc.clockwise && sweep < 0. {
            sweep += TAU
        } else if !arc.clockwise && sweep > 0. {
            sweep -= TAU
        }
        self.ellipse(center, r, angle, start, sweep);
        if let Some(PathEl::Cubic(_, _, p)) = self.path.0.last_mut() {
            *p = end
        }
        self.current = end;
    }
    fn ellipse(&mut self, center: Point, r: Size, angle: f64, start: f64, sweep: f64) {
        let n = (sweep.abs() / FRAC_PI_2 - 1e-12).ceil().max(1.) as usize;
        let step = sweep / n as f64;
        let k = (step / 4.).tan() * 4. / 3.;
        let (s, c) = angle.sin_cos();
        let map = |x: f64, y: f64| add(center, Point::new(c * r.w * x - s * r.h * y, s * r.w * x + c * r.h * y));
        for i in 0..n {
            let a = start + i as f64 * step;
            let (y, x) = a.sin_cos();
            let (v, u) = (a + step).sin_cos();
            self.push(PathEl::Cubic(map(x - k * y, y + k * x), map(u + k * v, v - k * u), map(u, v)))
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    pub offset: usize,
}
struct Parser<'a> {
    s: &'a str,
    i: usize,
}
impl Parser<'_> {
    fn peek(&self) -> u8 {
        self.s.as_bytes().get(self.i).copied().unwrap_or(0)
    }
    fn skip(&mut self) {
        while self.peek().is_ascii_whitespace() {
            self.i += 1
        }
    }
    fn separator(&mut self) {
        self.skip();
        if self.peek() == b',' {
            self.i += 1;
            self.skip()
        }
    }
    fn number(&mut self) -> Result<f64, Error> {
        self.separator();
        let start = self.i;
        if matches!(self.peek(), b'+' | b'-') {
            self.i += 1
        }
        while self.peek().is_ascii_digit() {
            self.i += 1
        }
        if self.peek() == b'.' {
            self.i += 1;
            while self.peek().is_ascii_digit() {
                self.i += 1
            }
        }
        if matches!(self.peek(), b'e' | b'E') {
            self.i += 1;
            if matches!(self.peek(), b'+' | b'-') {
                self.i += 1
            }
            while self.peek().is_ascii_digit() {
                self.i += 1
            }
        }
        self.s[start..self.i].parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(Error { offset: start })
    }
    fn flag(&mut self) -> Result<bool, Error> {
        self.separator();
        let b = self.peek();
        if b != b'0' && b != b'1' {
            return Err(Error { offset: self.i });
        }
        self.i += 1;
        Ok(b == b'1')
    }
    fn pair(&mut self, base: Point) -> Result<Point, Error> {
        Ok(add(base, Point::new(self.number()?, self.number()?)))
    }
}
pub fn parse(data: &str) -> Result<Path, Error> {
    let mut builder = Builder::default();
    builder.svg(data)?;
    Ok(builder.path)
}
impl Builder {
    pub fn svg(&mut self, data: &str) -> Result<(), Error> {
        let mut p = Parser { s: data, i: 0 };
        let mut cmd = 0u8;
        let (mut quad, mut cubic) = (None, None);
        loop {
            p.skip();
            if p.i == data.len() {
                break;
            }
            if p.peek().is_ascii_alphabetic() {
                cmd = p.peek();
                p.i += 1
            }
            let here = self.current;
            let base = if cmd.is_ascii_lowercase() { here } else { Point::default() };
            let reflect = |control: Option<Point>| sub(mul(here, 2.), control.unwrap_or(here));
            let (q, c) = (quad.take(), cubic.take());
            match cmd.to_ascii_uppercase() {
                b'M' => {
                    self.push(PathEl::Move(p.pair(base)?));
                    cmd = if cmd == b'm' { b'l' } else { b'L' }
                }
                b'L' => self.push(PathEl::Line(p.pair(base)?)),
                b'H' => self.push(PathEl::Line(Point::new(base.x + p.number()?, here.y))),
                b'V' => self.push(PathEl::Line(Point::new(here.x, base.y + p.number()?))),
                b'Q' | b'T' => {
                    let a = if cmd.eq_ignore_ascii_case(&b'T') { reflect(q) } else { p.pair(base)? };
                    quad = Some(a);
                    self.push(PathEl::Quad(a, p.pair(base)?))
                }
                b'C' | b'S' => {
                    let a = if cmd.eq_ignore_ascii_case(&b'S') { reflect(c) } else { p.pair(base)? };
                    let b = p.pair(base)?;
                    cubic = Some(b);
                    self.push(PathEl::Cubic(a, b, p.pair(base)?))
                }
                b'A' => {
                    let arc = Arc {
                        radii: Size::new(p.number()?, p.number()?),
                        rotation: p.number()?,
                        large: p.flag()?,
                        clockwise: p.flag()?,
                    };
                    self.arc(arc, p.pair(base)?)
                }
                b'Z' => {
                    self.push(PathEl::Close);
                    cmd = 0
                }
                _ => return Err(Error { offset: p.i }),
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Curve([Point; 4]);
impl Curve {
    fn split(self, t: f64) -> (Self, Self) {
        let [a, b, c, d] = self.0;
        let u = lerp(a, b, t);
        let v = lerp(b, c, t);
        let w = lerp(c, d, t);
        let l = lerp(u, v, t);
        let r = lerp(v, w, t);
        let p = lerp(l, r, t);
        (Self([a, u, l, p]), Self([p, r, w, d]))
    }
    fn length(self, depth: u8) -> f64 {
        let [a, b, c, d] = self.0;
        let poly = dist(a, b) + dist(b, c) + dist(c, d);
        if depth == 0 || poly - dist(a, d) <= 0.01 {
            return poly;
        }
        let (l, r) = self.split(0.5);
        l.length(depth - 1) + r.length(depth - 1)
    }
}
/// Segment boundaries are length-weighted. Within each segment Qt advances
/// the curve parameter linearly. Build once, sample without allocation.
#[derive(Default)]
pub struct Sampler {
    segments: Vec<(f64, Curve)>,
    last: Point,
}
#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub point: Point,
    /// Clockwise degrees, equivalent to PathAnimation.RightFirst modulo 360.
    pub angle: f64,
}
impl Sampler {
    pub fn new(path: &Path) -> Self {
        let mut s = Self::default();
        s.reset(path);
        s
    }
    pub fn reset(&mut self, path: &Path) {
        self.segments.clear();
        let mut p = Point::default();
        let mut start = p;
        let mut length = 0.;
        for &e in &path.0 {
            let (a, b, q) = match e {
                PathEl::Move(to) => {
                    p = to;
                    start = p;
                    continue;
                }
                PathEl::Line(_) | PathEl::Close => {
                    let q = if let PathEl::Line(to) = e { to } else { start };
                    (lerp(p, q, 1. / 3.), lerp(p, q, 2. / 3.), q)
                }
                PathEl::Quad(c, to) => (lerp(p, c, 2. / 3.), lerp(to, c, 2. / 3.), to),
                PathEl::Cubic(a, b, to) => (a, b, to),
            };
            let curve = Curve([p, a, b, q]);
            let len = curve.length(16);
            if len > 0. {
                length += len;
                self.segments.push((length, curve))
            }
            p = q;
        }
        self.last = p;
    }
    pub fn length(&self) -> f64 {
        self.segments.last().map_or(0., |s| s.0)
    }
    pub fn sample(&self, fraction: f64) -> Sample {
        let distance = self.length() * fraction.clamp(0., 1.);
        let i = self.segments.partition_point(|s| s.0 < distance);
        let Some(&(end, curve)) = self.segments.get(i) else { return Sample { point: self.last, angle: 0. } };
        let start = if i == 0 { 0. } else { self.segments[i - 1].0 };
        let t = (distance - start) / (end - start);
        let (l, r) = curve.split(t);
        let mut tangent = sub(r.0[1], l.0[2]);
        if tangent == Point::default() {
            tangent = if t < 0.5 { sub(curve.0[2], curve.0[0]) } else { sub(curve.0[3], curve.0[1]) }
        }
        Sample { point: l.0[3], angle: tangent.y.atan2(tangent.x).to_degrees() }
    }
}
#[test]
fn qt_paths() {
    let mut rows = include_str!("../tests/data/svgpath.txt").lines();
    while let Some(data) = rows.next() {
        let p = Point::new;
        let mut builder = Builder::default();
        if data.starts_with('M') {
            builder.svg(data).unwrap()
        } else if data == "7" {
            let lines: [&[Point]; 2] = [&[p(0., 0.), p(10., 0.)], &[p(20., 0.), p(30., 0.)]];
            for l in lines {
                builder.append(Element::Polyline(l), Relative::default())
            }
        } else {
            use Element::*;
            let pts = [p(10., 10.), p(20., 20.)];
            builder.append(
                match data {
                    "0" => Line(p(20., 10.)),
                    "1" => Quad(p(100., 0.), p(100., 100.)),
                    "2" => Cubic(p(100., 0.), p(100., 0.), p(100., 100.)),
                    "3" => Arc(
                        self::Arc { radii: Size::new(50., 50.), rotation: 0., large: false, clockwise: true },
                        p(50., 50.),
                    ),
                    "4" => AngleArc {
                        center: p(10., 10.),
                        radii: Size::new(10., 10.),
                        start: 0.,
                        sweep: 90.,
                        move_to_start: true,
                    },
                    "5" => Rectangle { rect: Rect::new(10., 10., 60., 40.), radii: [5.; 4], bevel: [false; 4] },
                    "6" => Polyline(&pts),
                    _ => panic!("{data}"),
                },
                Relative::default(),
            );
        }
        let sampler = Sampler::new(&builder.path);
        for _ in 0..8 {
            let mut values = rows.next().unwrap().split_whitespace().map(|v| v.parse::<f64>().unwrap());
            let mut n = || values.next().unwrap();
            let t = n();
            let s = sampler.sample(t);
            let expected = p(n(), n());
            let angle = n();
            let diff = (s.angle - angle + 180.).rem_euclid(360.) - 180.;
            assert!(dist(s.point, expected) < 0.001 && diff.abs() < 0.001, "{data} {t}: {s:?} vs {expected:?} {angle}");
        }
    }
}
#[test]
fn malformed() {
    for s in ["M1", "L+e", "µ", "M0 0Z2", "M0 0A1 1 0 2 0 3 4", "M1e999 0"] {
        assert!(parse(s).is_err())
    }
}
