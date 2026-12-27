use dux_engine::{Atom, Error, Making, Recipe, class};
use dux_native::{Fade, Insertion};
use dux_quick::{
    effects::{MULTI, multi},
    texture::{SOURCE, source},
};
use dux_scene::{Affine, Point, Rect};

use super::*;

class! {
    SLICES "RuneSlice": ITEM, mod slices {
        state: |_| Rc::new(Slice::default());
    }
}

#[derive(Default)]
struct Slice(RefCell<Option<Cmd>>);

struct Paint;

impl Native for Slice {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Paint);
    }
}

impl Visual for Paint {
    fn paint(&self, o: &Obj, list: &mut DisplayList) {
        list.cmds.extend(o.state::<Slice>().unwrap().0.borrow().iter().cloned());
    }
}

struct Clip<S>(PhantomData<S>);

impl<S: View> Visual for Clip<S> {
    fn clip(&self, o: &Obj) -> dux_scene::Clip {
        dux_scene::Clip { rect: item::local_rect(o), radii: o.state::<Site>().unwrap().radii.get() }
    }
    fn touches(&self, o: &Obj, p: Point) -> bool {
        self.contains(o, p)
    }
    fn contains(&self, o: &Obj, p: Point) -> bool {
        if !item::local_rect(o).contains(p) {
            return false;
        }
        let Some(host) = item::parent_item(o) else { return false };
        let mount = Mount::<S>::of(&host);
        let x = (p.x + o.num(item::item::X)) as f32;
        let y = (p.y + o.num(item::item::Y)) as f32;
        let tree = mount.tree.borrow();
        let Some(tree) = tree.as_ref() else { return false };
        let rt = tree.core();
        let Some(target) = rt.primary_target(x, y) else { return true };
        rt.tree.node(target).vis.mark == o.state::<Site>().unwrap().mark.get()
    }
}

#[derive(Default)]
struct Site {
    mark: Cell<u32>,
    radii: Cell<[f64; 4]>,
}

impl Native for Site {}

class! {
    VIEWPORT "QmlViewport": ITEM, mod viewport {
        state: |_| Rc::new(Site::default());
    }
}

class! {
    STRIPS "FadedSlot": ITEM, mod strips {
        state: |_| Rc::new(Faded::default());
    }
}

/// The radii of the slot's clip where a corner is in sight and what the slot shows gets into it.
fn corners_reached(slot: &Insertion, around: Rect, shown: Rect) -> [f64; 4] {
    let whole = slot.clip;
    std::array::from_fn(|corner| {
        let radius = slot.radii[corner];
        let (is_right, is_below) = (matches!(corner, 1 | 2), corner > 1);
        let x = |r: Rect| if is_right { r.right() } else { r.x };
        let y = |r: Rect| if is_below { r.bottom() } else { r.y };
        let is_cut_off = (x(whole), y(whole)) != (x(around), y(around));
        let left = x(whole) - if is_right { radius } else { 0. };
        let top = y(whole) - if is_below { radius } else { 0. };
        let is_reached = !Rect::new(left, top, radius, radius).intersect(shown).is_empty();
        if is_reached && !is_cut_off { radius } else { 0. }
    })
}

const STRIPS_AT_AN_EDGE: f64 = 64.;
const LISTS_IN_A_TEXTURE: f64 = 4.;

#[derive(Default)]
struct Faded(RefCell<Option<Shown>>);

#[derive(Clone, PartialEq)]
struct Shown {
    source: Obj,
    fade: Fade,
    clip: Rect,
    content: Rect,
}

impl Native for Faded {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Strips);
    }
}

struct Strips;

/// Cuts a side into strips of whole pixels where it fades and one between them.
fn cuts(from: f64, to: f64, depths: [f64; 2], around: [f64; 2], pixel: f64) -> Vec<(f64, f64)> {
    let inner = [(around[0] + depths[0]).clamp(from, to), (around[1] - depths[1]).clamp(from, to)];
    let middle = inner[1].max(inner[0]);
    let slack = pixel / 100.;
    let strips = |from: f64, to: f64, depth: f64| {
        let step = (depth / pixel / STRIPS_AT_AN_EDGE).ceil().max(1.) * pixel;
        let numbers = match to - from > slack {
            true => ((from + slack) / step).floor() as i64..((to - slack) / step).ceil() as i64,
            false => 0..0,
        };
        numbers.map(move |n| ((n as f64 * step).max(from), ((n + 1) as f64 * step).min(to)))
    };
    let between = (middle > inner[0]).then_some((inner[0], middle));
    strips(from, inner[0], depths[0]).chain(between).chain(strips(middle, to, depths[1])).collect()
}

impl Visual for Strips {
    fn paint(&self, o: &Obj, list: &mut DisplayList) {
        let Some(shown) = o.state::<Faded>().unwrap().0.borrow().clone() else { return };
        let Shown { source, fade, clip, content } = shown;
        let Some((texture, sampling)) = dux_quick::texture::sample(&source, o, list) else { return };
        let pixel = 1. / scene::of(o).map_or(1., |s| s.scale());
        let (a, [left, top, right, bottom]) = (fade.around, fade.depths());
        let seen = clip.intersect(content);
        let columns = cuts(seen.x, seen.right(), [left, right], [a.x, a.right()], pixel);
        for (y, below) in cuts(seen.y, seen.bottom(), [top, bottom], [a.y, a.bottom()], pixel) {
            for &(x, beside) in &columns {
                let opacity = fade.alpha(Point::new((x + beside) / 2., (y + below) / 2.)) as f32;
                let rect = Rect::new(x - clip.x, y - clip.y, beside - x, below - y);
                list.cmds.extend([
                    Cmd::PushClip(dux_scene::Clip { rect, radii: [0.; 4] }),
                    Cmd::Save { transform: Affine::IDENTITY, opacity },
                    dux_scene::ImageCmd {
                        source: texture.clone(),
                        src: Rect::default(),
                        dst: content.translate(-clip.x, -clip.y),
                        radii: [0.; 4],
                        sampling,
                        tint: Color::WHITE,
                    }
                    .into(),
                    Cmd::Restore,
                    Cmd::PopClip,
                ]);
            }
        }
    }
}

/// How a slot shows, but for where.
#[derive(Clone, Copy, PartialEq)]
struct Pose {
    plane: Rect,
    clip: Size,
    radii: [f64; 4],
    rotation: f64,
    scale: f64,
    blur: f64,
    opacity: f32,
}

pub(super) struct Part {
    pub(super) viewport: Obj,
    plane: Obj,
    picture: std::cell::OnceCell<Obj>,
    blurred: std::cell::OnceCell<Obj>,
    faded: std::cell::OnceCell<Obj>,
    content: Obj,
    above: Obj,
    pose: Cell<Option<Pose>>,
    implicit: Cell<Size>,
    is_hidden: Cell<bool>,
}

impl Part {
    /// How far a list has to scroll until `inner` shows. `None` if nothing of the slot does.
    fn distance_to(&self, inner: &Obj) -> Option<f64> {
        if self.is_hidden.get() {
            return None;
        }
        let r = item::map(inner, Some(&self.viewport))?.map_rect(item::local_rect(inner));
        let below = r.bottom() - self.viewport.num(item::item::HEIGHT);
        Some(if r.y < 0. { r.y } else { below.clamp(0., r.y) })
    }

    /// The content as a texture, which stands in for it.
    fn picture(&self) -> &Obj {
        let picture = self.picture.get_or_init(|| {
            let source = Obj::of(self.content.engine(), &SOURCE);
            source.set_parent(Some(&self.plane));
            source.set(source::ITEM, Value::Object(self.content.clone()));
            source
        });
        item::set_geometry(picture, item::local_rect(&self.content));
        picture
    }

    fn blur(&self, sigma: f64) {
        if sigma <= 0. {
            if let Some(effect) = self.blurred.get() {
                effect.set(item::item::VISIBLE, false);
            }
            return;
        }
        let source = self.picture();
        let effect = self.blurred.get_or_init(|| {
            let effect = Obj::of(self.content.engine(), &MULTI);
            effect.set_parent(Some(&self.plane));
            item::set_parent_item(&effect, Some(&self.plane));
            effect.set(multi::SOURCE, Value::Object(source.clone()));
            effect.set(multi::BLUR_ENABLED, true);
            effect
        });
        item::set_geometry(effect, item::local_rect(&self.content));
        let radius = sigma * 2.;
        effect.set(multi::MAX, radius.ceil());
        effect.set(multi::BLUR, radius / radius.ceil());
        effect.set(item::item::VISIBLE, true);
    }

    fn fade(&self, fade: Option<Fade>, clip: Rect, content: Rect) {
        let Some(fade) = fade else {
            if let Some(strips) = self.faded.get() {
                strips.set(item::item::VISIBLE, false);
                strips.state::<Faded>().unwrap().0.take();
            }
            return;
        };
        let shown = Some(Shown { source: self.picture().clone(), fade, clip, content });
        let strips = self.faded.get_or_init(|| {
            let strips = Obj::of(self.content.engine(), &STRIPS);
            strips.set_parent(Some(&self.viewport));
            item::set_parent_item(&strips, Some(&self.viewport));
            strips
        });
        item::set_geometry(strips, Rect::new(0., 0., clip.w, clip.h));
        strips.set(item::item::VISIBLE, true);
        let state = &strips.state::<Faded>().unwrap().0;
        if *state.borrow() != shown {
            state.replace(shown);
            item::update(strips);
        }
    }

    fn place(&self, slot: &Insertion, size: Size) {
        let r = slot.rect;
        let (cx, cy) = (r.x + r.w / 2., r.y + r.h / 2.);
        let visual =
            Affine::translate(cx, cy).then_inner(Affine::rotate(slot.rotation)).then_inner(Affine::translate(-cx, -cy));
        let bounds = visual.map_rect(r.inflate(2. * slot.blur));
        let can_fade = |f: &Fade| {
            slot.blur <= 0. && slot.rotation == 0. && r.w * r.h <= LISTS_IN_A_TEXTURE * f.around.w * f.around.h
        };
        let fade = slot.fade.filter(can_fade);
        let inside = match slot.fade {
            Some(cut) if fade.is_none() => slot.clip.intersect(cut.middle()),
            _ => slot.clip,
        };
        let around = inside.intersect(Rect::new(0., 0., size.w, size.h));
        let radii = corners_reached(slot, around, bounds.intersect(around));
        let is_round = radii != [0.; 4];
        let clip = if is_round { around } else { bounds.intersect(around) };
        let (w, h) = (r.w / slot.scale, r.h / slot.scale);
        let plane = Rect::new(cx - w / 2. - clip.x, cy - h / 2. - clip.y, w, h);
        item::set_geometry(&self.viewport, clip);
        let pose = Pose {
            plane,
            clip: Size::new(clip.w, clip.h),
            radii,
            rotation: slot.rotation,
            scale: slot.scale,
            blur: slot.blur,
            opacity: slot.opacity,
        };
        let is_same = self.pose.replace(fade.is_none().then_some(pose)) == Some(pose);
        if is_same && fade.is_none() && item::local_rect(&self.content) == Rect::new(0., 0., w, h) {
            return;
        }
        if self.viewport.state::<Site>().unwrap().radii.replace(radii) != radii {
            item::update(&self.viewport);
        }
        self.plane.set(item::item::CLIP, is_round);
        item::set_geometry(&self.plane, plane);
        self.plane.set(item::item::ROTATION, slot.rotation);
        self.plane.set(item::item::SCALE, slot.scale);
        item::set_geometry(&self.content, Rect::new(0., 0., w, h));
        let fade = fade.filter(|_| !clip.is_empty());
        self.blur(slot.blur / slot.scale);
        self.fade(fade, clip, r);
        if let Some(picture) = self.picture.get() {
            picture.set(source::HIDE, slot.blur > 0. || fade.is_some());
        }
        self.viewport.set(item::item::OPACITY, f64::from(slot.opacity));
        self.show(true, !clip.is_empty());
    }

    /// As in a `ListView`, what is only out of view stays visible to its QML.
    fn show(&self, is_there: bool, in_view: bool) {
        if !in_view {
            self.pose.take();
        }
        if self.is_hidden.replace(!in_view) == in_view {
            item::hide(&self.viewport, !in_view);
        }
        self.viewport.set(item::item::VISIBLE, is_there);
    }
}

#[derive(Default)]
pub(super) struct Parts {
    pub(super) lists: super::qml_rows::Lists,
    made: Cell<u32>,
    live: RefCell<Vec<(u32, Rc<Part>)>>,
}

impl Parts {
    pub(super) fn is_empty(&self) -> bool {
        self.live.borrow().is_empty() && self.lists.is_empty()
    }

    pub(super) fn made(&self) -> u32 {
        self.made.get()
    }

    pub(super) fn find(&self, mark: u32) -> Option<Rc<Part>> {
        self.live.borrow().iter().find(|(m, _)| *m == mark).map(|(_, part)| part.clone())
    }

    fn around(&self, inner: &Obj) -> Option<(u32, Rc<Part>)> {
        let above: Vec<Obj> = std::iter::successors(Some(inner.clone()), item::parent_item).collect();
        self.live.borrow().iter().find(|(_, part)| above.contains(&part.viewport)).cloned()
    }

    pub(super) fn clear(&self) {
        self.live.take();
    }

    // A row that is still leaving draws its mark, so no other part may get it.
    fn add(&self, part: Rc<Part>) -> u32 {
        let mark = u32::MAX - self.made.replace(self.made.get() + 1);
        self.live.borrow_mut().push((mark, part));
        mark
    }

    fn remove(&self, mark: u32) {
        self.live.borrow_mut().retain(|(m, _)| *m != mark);
    }
}

/// A component instance in a live view. Keep one handle per logical child. Dropping it destroys the instance.
pub struct QmlElement {
    key: String,
    mark: u32,
    part: Rc<Part>,
    home: std::rc::Weak<Parts>,
}

impl Drop for QmlElement {
    fn drop(&mut self) {
        if let Some(home) = self.home.upgrade() {
            home.remove(self.mark);
        }
        for item in [&self.part.viewport, &self.part.above] {
            item.destroy_later();
        }
    }
}

impl QmlElement {
    pub(super) fn mark(&self) -> u32 {
        self.mark
    }

    pub(super) fn implicit_height(&self) -> f64 {
        self.object().num(item::item::IMPLICIT_HEIGHT)
    }

    pub fn object(&self) -> &Obj {
        &self.part.content
    }

    pub fn element(&self) -> El {
        let size = self.part.implicit.get();
        rune::el()
            .key(self.key.clone())
            .size(size.w as f32, size.h as f32)
            .focusable(true)
            .preserve_focus_on_press(true)
            .effect(self.mark)
            .effect_applies_opacity(true)
            .hit()
    }
}

impl<S: View> Mount<S> {
    /// Bindings see initial values before completion.
    pub fn component(o: &Obj, key: &str, url: &str, inputs: &[(&str, Value)]) -> Result<QmlElement, Vec<Error>> {
        if S::SNAPSHOT || S::SNAPSHOT_BUTTON {
            return Err(vec![Error::new("QML elements require a live tree")]);
        }
        Self::make(o, key, &Recipe::Type(o.engine().load(url)?), inputs, None)
    }

    pub(super) fn make(
        o: &Obj,
        key: &str,
        recipe: &Recipe,
        inputs: &[(&str, Value)],
        width: Option<f64>,
    ) -> Result<QmlElement, Vec<Error>> {
        let one = |e| vec![e];
        let engine = o.engine();
        let viewport = Obj::of(engine, &VIEWPORT);
        viewport.set(item::item::CLIP, true);
        viewport.set(item::item::VISIBLE, false);
        item::set_visual(&viewport, &Clip::<S>(PhantomData));
        let plane = Obj::of(engine, &ITEM);
        plane.set_parent(Some(&viewport));
        item::set_parent_item(&plane, Some(&viewport));
        let build = || -> Result<Obj, Error> {
            let mut making = Making::start(engine, recipe, Some(&plane), None, None)?;
            if !item::is_item(making.root()) {
                return Err(Error::new("QML element root must be an Item"));
            }
            for &(name, ref value) in inputs {
                let slot = making
                    .root()
                    .ty()
                    .slot(Atom::new(name))
                    .ok_or_else(|| Error::new(format!("unknown QML input {name}")))?;
                making.init(slot, value.clone())?;
            }
            if let Some(width) = width {
                making.init(item::item::WIDTH, Value::Number(width))?;
            }
            making.finish()
        };
        let content = match build() {
            Ok(content) => content,
            Err(e) => {
                viewport.destroy();
                return Err(one(e));
            }
        };
        item::set_parent_item(&content, Some(&plane));
        if width.is_some() {
            polish::ensure(&content);
        }
        let above = Obj::of(engine, &SLICES);
        for child in [&viewport, &above] {
            child.set_parent(Some(o));
            item::set_parent_item(child, Some(o));
        }
        let implicit = |o: &Obj| Size::new(o.num(item::item::IMPLICIT_WIDTH), o.num(item::item::IMPLICIT_HEIGHT));
        let part = Rc::new(Part {
            plane,
            picture: Default::default(),
            blurred: Default::default(),
            faded: Default::default(),
            implicit: Cell::new(implicit(&content)),
            viewport,
            content,
            above,
            pose: Cell::default(),
            is_hidden: Cell::new(false),
        });
        let owner = o.downgrade();
        let weak = Rc::downgrade(&part);
        item::watch(&part.content, move |root, change| {
            if matches!(change, Change::ImplicitWidth | Change::ImplicitHeight)
                && let (Some(host), Some(part)) = (owner.upgrade(), weak.upgrade())
            {
                part.implicit.set(implicit(root));
                let mount = Self::of(&host);
                mount.relayout.set(true);
                mount.measure.set(true);
                mount.schedule(&host);
            }
        });
        let parts = &Self::of(o).parts;
        let mark = parts.add(part.clone());
        part.viewport.state::<Site>().unwrap().mark.set(mark);
        Ok(QmlElement { key: key.to_owned(), mark, part, home: Rc::downgrade(parts) })
    }

    #[cfg(test)]
    pub(super) fn is_out_of_view(&self, inner: &Obj) -> bool {
        self.parts.around(inner).is_none_or(|(_, part)| part.is_hidden.get())
    }

    /// Scrolls the lists around the slot that `inner` is in until it can be seen.
    pub(super) fn show_in_slot(&self, o: &Obj, inner: &Obj) {
        let Some((mark, part)) = self.parts.around(inner) else { return };
        if part.distance_to(inner) == Some(0.) {
            return;
        }
        let paths = self.read(|rt| {
            let path = |at: usize| rt.tree.node(at).path.to_string();
            let (at, _) = rt.tree.iter_present_slot_nodes().find(|(_, n)| n.vis.mark == mark)?;
            let list = std::iter::successors(Some(at), |&i| rt.tree.node(i).parent());
            Some((path(at), list.into_iter().find(|&i| rt.tree.node(i).scroll.is_some()).map(path)))
        });
        let Some((slot, Some(list))) = paths else { return };
        Self::update(o, |_, tx| tx.scroll_into_view(slot));
        self.advance(o);
        let Some(rest) = part.distance_to(inner).filter(|rest| *rest != 0.) else { return };
        Self::update(o, |_, tx| {
            tx.instant();
            tx.scroll_by_f64(list, None, Some(rest));
        });
        self.advance(o);
    }

    pub(super) fn place(&self, o: &Obj, size: Size, slots: Vec<Insertion>) {
        if self.parts.is_empty() {
            return;
        }
        let parts = self.parts.live.borrow().clone();
        let is_absent = |mark: &u32| !slots.iter().any(|slot| slot.mark == *mark);
        let absent: Vec<_> = parts.iter().filter(|(mark, _)| is_absent(mark)).collect();
        if !absent.is_empty() {
            let in_tree: Vec<(u32, [f32; 2])> = self.read(|rt| {
                let marked = rt.tree.iter_present_slot_nodes().filter(|(_, n)| n.vis.mark != 0);
                let size = |at| rt.target_rect_in_window(at);
                marked.map(|(at, n)| (n.vis.mark, size(at))).map(|(mark, [_, _, w, h])| (mark, [w, h])).collect()
            });
            let size_of = |mark: u32| in_tree.iter().find(|(m, _)| *m == mark).map(|(_, size)| size.map(f64::from));
            let focus = scene::of(o).and_then(|s| s.focus_item());
            let has_focus = |part: &Part| focus.as_ref().is_some_and(|f| scene::is_within(f, &part.viewport));
            self.parts.lists.drop_far(|mark| {
                size_of(mark).is_some() || parts.iter().any(|(of, part)| *of == mark && has_focus(part))
            });
            for (mark, part) in absent {
                let size = size_of(*mark);
                if let Some([w, h]) = size {
                    item::set_size(&part.content, w, h);
                }
                part.show(size.is_some() || has_focus(part), false);
                part.above.set(item::item::VISIBLE, false);
                part.above.state::<Slice>().unwrap().0.take();
            }
        }
        for (order, slot) in slots.into_iter().enumerate() {
            let Some((_, part)) = parts.iter().find(|(mark, _)| *mark == slot.mark) else { continue };
            let z = (order * 2) as f64;
            part.viewport.set(item::item::Z, z);
            part.place(&slot, size);
            let is_blank = matches!(&slot.after, Cmd::List(list) if list.cmds.is_empty());
            part.above.set(item::item::VISIBLE, !is_blank);
            if is_blank {
                continue;
            }
            part.above.set(item::item::Z, z + 1.);
            item::set_size(&part.above, size.w, size.h);
            part.above.state::<Slice>().unwrap().0.replace(Some(slot.after));
            item::update(&part.above);
        }
    }
}
