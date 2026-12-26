use super::*;
use dux_engine::{Error, builtin};
use dux_scene::{Cmd, DisplayList, ImageCmd};
use std::collections::BTreeMap;
#[derive(Default)]
pub(super) struct Resources {
    images: RefCell<BTreeMap<Slot, Obj>>,
    pub colored: Cell<bool>,
    delegates: RefCell<BTreeMap<u64, Delegate>>,
    queue: RefCell<Vec<WeakObj>>,
    frozen: RefCell<HashSet<u64>>,
}
struct Delegate {
    item: Obj,
    owned: bool,
    old: WeakObj,
}
impl Delegate {
    fn detach(self) {
        let item = self.item;
        if item.is_destroyed() {
            return;
        }
        let a = item.attached(&ATTACHED);
        a.emit(attached::DETACHED, &[]);
        a.set(attached::PARTICLE, Value::Null);
        if self.owned { item.destroy_later() } else { item::set_parent_item(&item, self.old.upgrade().as_ref()) }
    }
}
pub(super) fn load(o: &Obj, path: &str, status: bool) -> Obj {
    let img = Obj::of(o.engine(), &image::IMAGE);
    img.set_parent(Some(o));
    img.on(item::changed(image::image_base::STATUS), move |i, _| {
        if let Some(o) = i.parent()
            && o.is_class(&IMAGE)
        {
            if status {
                o.set(img::STATUS, i.num(image::image_base::STATUS))
            }
            item::update(&o)
        }
    });
    img.set(image::image_base::SOURCE, Value::Url(image::resolve(o, path).into()));
    img
}
const SHEET: usize = 1024;
impl Resources {
    pub fn load(&self, o: &Obj) {
        for (_, old) in self.images.take() {
            old.destroy()
        }
        let mut sources = vec![];
        if o.is_class(&IMAGE) {
            o.set(img::STATUS, 0);
            for slot in [img::SOURCE, img::COLORS, img::SIZES, img::OPACITIES] {
                sources.push((slot, o.string(slot)))
            }
            if let Value::List(entries) = o.get(img::SPRITES) {
                for (i, s) in entries.to_vec().iter().enumerate() {
                    sources.push((SHEET + i, s.string(crate::sprite::s::SOURCE)))
                }
            }
        } else {
            sources.push((turb::SOURCE, o.string(turb::SOURCE)))
        }
        for (slot, path) in sources {
            if path.is_empty() {
                continue;
            }
            let img = load(o, &path, o.is_class(&IMAGE) && (slot == img::SOURCE || slot >= SHEET));
            self.images.borrow_mut().insert(slot, img);
        }
    }
    pub fn pixel(&self, id: Slot, u: f64, v: f64) -> Option<Color> {
        let img = self.images.borrow().get(&id).cloned()?;
        let p = image::pixels(&img)?;
        let x = (u.clamp(0., 1.) * (p.width - 1) as f64) as usize;
        let y = (v.clamp(0., 1.) * (p.height - 1) as f64) as usize;
        let at = (y * p.width as usize + x) * 4;
        let c = &p.rgba[at..at + 4];
        Some(Color::from_u8(c[0], c[1], c[2], c[3]))
    }
    pub fn frozen(&self, id: u64) -> bool {
        self.frozen.borrow().contains(&id)
    }
    pub fn clear(&self) {
        for (_, d) in self.delegates.take() {
            d.detach()
        }
        self.frozen.borrow_mut().clear();
    }
    pub fn delegates(&self, sys: &Obj, o: &Obj, ps: &[Particle]) {
        let mut old = self.delegates.take();
        let groups = groups(o);
        let map = item::map(sys, Some(o)).unwrap_or_default();
        for p in ps.iter().filter(|p| groups.contains(&p.group)) {
            let d = if let Some(d) = old.remove(&p.id) {
                d
            } else {
                let taken = self.queue.borrow_mut().pop().and_then(|w| w.upgrade());
                let d = if let Some(i) = taken {
                    let old = item::parent_item(&i).map(|p| p.downgrade()).unwrap_or_default();
                    item::set_parent_item(&i, Some(o));
                    Delegate { item: i, old, owned: false }
                } else {
                    let Some(c) = o.obj(items::DELEGATE) else { continue };
                    let made = builtin::begin(&c, Some(o), None).and_then(|m| {
                        if !m.root().is_class(&ITEM) {
                            return Err(Error::new("ItemParticle delegate must be an Item"));
                        }
                        item::set_parent_item(m.root(), Some(o));
                        m.finish()
                    });
                    let item = match made {
                        Ok(i) => i,
                        Err(e) => {
                            o.engine().warn(&e);
                            break;
                        }
                    };
                    Delegate { item, old: WeakObj::default(), owned: true }
                };
                let a = d.item.attached(&ATTACHED);
                a.set(attached::PARTICLE, o.clone());
                a.emit(attached::ATTACHED, &[]);
                d
            };
            let i = d.item.clone();
            if i.is_destroyed() {
                continue;
            }
            self.delegates.borrow_mut().insert(p.id, d);
            if self.frozen(p.id) {
                continue;
            }
            let pos = map.map(p.p);
            i.set_together(&[
                (base::X, (pos.x - i.num(base::WIDTH) * 0.5).into()),
                (base::Y, (pos.y - i.num(base::HEIGHT) * 0.5).into()),
            ]);
            if o.flag(items::FADE) {
                i.set(base::OPACITY, fade(p))
            }
        }
        for (id, d) in old {
            self.frozen.borrow_mut().remove(&id);
            d.detach()
        }
    }
}
pub(super) fn control(o: &Obj, a: &[Value], mode: i32) -> Result<Value, Error> {
    let Some(i) = a.first().and_then(Value::as_object).filter(item::is_item) else { return Ok(Value::Undefined) };
    let r = &node(o).resources;
    let id = r.delegates.borrow().iter().find(|(_, d)| d.item == i).map(|(id, _)| *id);
    if mode == 2 && id.is_none() {
        let mut queue = r.queue.borrow_mut();
        if a.get(1).is_some_and(Value::truthy) { queue.push(i.downgrade()) } else { queue.insert(0, i.downgrade()) }
    }
    if let Some(id) = id {
        match mode {
            0 => {
                r.frozen.borrow_mut().insert(id);
            }
            1 => {
                r.frozen.borrow_mut().remove(&id);
            }
            3 => {
                let d = r.delegates.borrow_mut().remove(&id);
                r.frozen.borrow_mut().remove(&id);
                if let Some(d) = d {
                    d.detach()
                }
            }
            _ => {}
        }
    }
    Ok(Value::Undefined)
}
fn fade(p: &Particle) -> f64 {
    let t = p.fraction();
    (t * 10.).min((1. - t) * 4.).clamp(0., 1.)
}
pub(super) struct Draw;
impl Visual for Draw {
    fn paint(&self, o: &Obj, l: &mut DisplayList) {
        if o.is_class(&ITEMS) {
            return;
        }
        let Some(sys) = o.obj(slot(o)).filter(|s| s.is_class(&SYSTEM)) else { return };
        let targets = groups(o);
        let map = item::map(&sys, Some(o)).unwrap_or_default();
        let r = &node(o).resources;
        let mut shader = DisplayList::default();
        if o.is_class(&SHADER_PARTICLE) {
            crate::shader::Draw.paint(o, &mut shader)
        }
        let s = system(&sys);
        for p in s.particles.borrow().iter().filter(|p| targets.contains(&p.group)) {
            let pos = map.map(p.p);
            let mut size = p.size();
            if o.is_class(&SHADER_PARTICLE) {
                for cmd in &shader.cmds {
                    if let Cmd::Shader(mut c) = cmd.clone() {
                        c.rect = Rect::new(pos.x - size / 2., pos.y - size / 2., size, size);
                        l.cmds.push(Cmd::Shader(c))
                    }
                }
                continue;
            }
            let mut sheet = None;
            let source = if let Value::List(sprites) = o.get(img::SPRITES)
                && !sprites.is_empty()
            {
                let entries = sprites.to_vec();
                let index = entries
                    .iter()
                    .position(|v| v.string(crate::sprite::s::NAME) == p.sprite)
                    .unwrap_or(p.frame[0] as usize % entries.len());
                sheet = Some(crate::sprite::Sheet::new(&entries[index], p.seed * 2. - 1.));
                SHEET + index
            } else {
                img::SOURCE
            };
            let Some((source, sampling)) = r.images.borrow().get(&source).and_then(image::texture) else { continue };
            let Some((w, h)) = source.size().map(|(w, h)| (f64::from(w), f64::from(h))) else { continue };
            let t = p.fraction();
            let rng = sample::Random::default();
            rng.seed(p.id);
            let mut tint =
                if r.colored.get() { o.get(img::COLOR).as_color().unwrap_or(Color::WHITE) } else { Color::WHITE };
            let vary = |channel: f32, slot| (channel + rng.vary(o.num(slot) + o.num(img::VAR)) as f32).clamp(0., 1.);
            tint.r = vary(tint.r, img::R) * p.color.r;
            tint.g = vary(tint.g, img::G) * p.color.g;
            tint.b = vary(tint.b, img::B) * p.color.b;
            tint.a *= p.color.a * (o.num(img::ALPHA) + rng.vary(o.num(img::DA))).clamp(0., 1.) as f32;
            match o.num(img::EFFECT) as i32 {
                1 => tint.a *= fade(p) as f32,
                2 => size *= fade(p),
                _ => {}
            }
            if let Some(c) = r.pixel(img::COLORS, t, 0.) {
                tint.r *= c.r;
                tint.g *= c.g;
                tint.b *= c.b;
                tint.a *= c.a
            }
            if let Some(c) = r.pixel(img::OPACITIES, t, 0.) {
                tint.a *= c.a
            }
            if let Some(c) = r.pixel(img::SIZES, t, 0.) {
                size *= f64::from(c.a)
            }
            let mut rotation = p.rotation
                + o.num(img::ROT)
                + rng.vary(o.num(img::DR))
                + (p.speed + o.num(img::SPEED) + rng.vary(o.num(img::DS))) * p.age;
            if p.auto || o.flag(img::AUTO) {
                rotation += p.v.y.atan2(p.v.x).to_degrees()
            }
            let vector = |slot, i: usize| o.obj(slot).map_or(p.basis[i], |d| rng.direction(Some(&d), p.p, &sys));
            let x = vector(img::X, 0);
            let y = vector(img::Y, 1);
            let tr = Affine::translate(pos.x, pos.y)
                .then_inner(Affine::rotate(rotation))
                .then_inner(Affine([x.x, x.y, y.x, y.y, 0., 0.]));
            let dst = Rect::new(-size * 0.5, -size * 0.5, size, size);
            l.cmds.push(Cmd::Save { transform: tr, opacity: 1. });
            let frame = sheet.as_ref().map_or(0., |sp| p.age * 1000. / sp.ms + p.frame[2]);
            for shift in 0..=1 {
                if shift == 1 {
                    if sheet.is_none() || !o.flag(img::INTERPOLATE) || frame.fract() <= 0. {
                        break;
                    }
                    tint.a *= frame.fract() as f32;
                }
                let src = sheet.as_ref().map_or(Rect::new(0., 0., w, h), |sp| sp.rect(w, h, frame as usize + shift));
                l.cmds.push(Cmd::from(ImageCmd { source: source.clone(), sampling, src, dst, tint, radii: [0.; 4] }))
            }
            l.cmds.push(Cmd::Restore);
        }
    }
}
