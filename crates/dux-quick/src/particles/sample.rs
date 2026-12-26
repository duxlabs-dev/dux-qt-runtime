use super::*;
#[derive(Default)]
pub(super) struct Mask(RefCell<Option<Obj>>);
impl Native for Mask {
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s != mask::SOURCE {
            return;
        }
        if let Some(old) = self.0.take() {
            old.destroy()
        }
        let source = o.string(s);
        if !source.is_empty() {
            self.0.replace(Some(paint::load(o, &source, false)));
        }
    }
}
pub(super) fn contains(shape: Option<&Obj>, r: Rect, p: Point) -> bool {
    if r.is_empty() {
        return true;
    }
    if !r.contains(p) {
        return false;
    }
    let Some(o) = shape else { return true };
    let (u, v) = ((p.x - r.x) / r.w, (p.y - r.y) / r.h);
    if o.is_class(&ELLIPSE) {
        return (u - 0.5).powi(2) + (v - 0.5).powi(2) <= 0.25;
    }
    if let Some(mask) = o.state::<Mask>() {
        let src = mask.0.borrow().clone();
        let Some(img) = src.as_ref().and_then(image::pixels) else { return false };
        let index = (v * img.height as f64) as usize * img.width as usize + (u * img.width as f64) as usize;
        return img.rgba.get(index * 4 + 3).is_some_and(|a| *a > 0);
    }
    true
}
#[derive(Default)]
pub(super) struct Random(Cell<u64>);
impl Random {
    pub fn seed(&self, n: u64) {
        self.0.set(n)
    }
    pub fn unit(&self) -> f64 {
        let n = self.0.get().wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0.set(n);
        (n >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn vary(&self, v: f64) -> f64 {
        if v == 0. { 0. } else { (self.unit() * 2. - 1.) * v }
    }
    pub fn shape(&self, shape: Option<&Obj>, r: Rect) -> Point {
        let at = |x, y| Point::new(r.x + x * r.w, r.y + y * r.h);
        let Some(o) = shape else { return at(self.unit(), self.unit()) };
        if o.is_class(&ELLIPSE) {
            // The radius itself is uniform, as observed from onEmitParticles.
            let d = if o.flag(ellipse::FILL) { self.unit() } else { 1. } * 0.5;
            let (s, c) = (self.unit() * std::f64::consts::TAU).sin_cos();
            return at(0.5 + d * c, 0.5 + d * s);
        }
        if o.is_class(&LINE) {
            let t = self.unit();
            return at(t, if o.flag(line::MIRROR) { 1. - t } else { t });
        }
        if o.is_class(&RECT) && !o.flag(rectangle::FILL) {
            let t = self.unit();
            let edge = (self.unit() * 2.).floor();
            return if self.unit() * (r.w + r.h) < r.w { at(t, edge) } else { at(edge, t) };
        }
        if o.is_class(&MASK) {
            for _ in 0..128 {
                let p = at(self.unit(), self.unit());
                if contains(shape, r, p) {
                    return p;
                }
            }
            return at(0., 0.);
        }
        at(self.unit(), self.unit())
    }
    pub fn direction(&self, d: Option<&Obj>, p: Point, sys: &Obj) -> Point {
        self.vector(d, p, sys, 0)
    }
    fn vector(&self, d: Option<&Obj>, p: Point, sys: &Obj, depth: usize) -> Point {
        let Some(o) = d.filter(|_| depth < 32) else { return Point::default() };
        let get = |v, d| o.num(v) + self.vary(o.num(d));
        if o.is_class(&POINT) {
            return Point::new(get(point::X, point::DX), get(point::Y, point::DY));
        }
        if o.is_class(&ANGLE) {
            let m = get(angle::M, angle::DM);
            let (s, c) = get(angle::A, angle::DA).to_radians().sin_cos();
            return Point::new(c * m, s * m);
        }
        if o.is_class(&TARGET) {
            let mut t = Point::new(o.num(target::X), o.num(target::Y));
            if let Some(obj) = o.obj(target::ITEM) {
                t = item::map(&obj, Some(sys))
                    .unwrap_or_default()
                    .map(Point::new(obj.num(base::WIDTH) / 2., obj.num(base::HEIGHT) / 2.))
            }
            let d = o.num(target::VAR);
            let (x, y) = (t.x - p.x + self.vary(d), t.y - p.y + self.vary(d));
            let m = get(target::M, target::DM) / if o.flag(target::PROP) { 1. } else { x.hypot(y).max(1e-10) };
            return Point::new(m * x, m * y);
        }
        let mut v = Point::default();
        if o.is_class(&SUM)
            && let Value::List(l) = o.get(sum::LIST)
        {
            for item in l.to_vec() {
                let delta = self.vector(Some(&item), p, sys, depth + 1);
                v.x += delta.x;
                v.y += delta.y;
            }
        }
        v
    }
}
