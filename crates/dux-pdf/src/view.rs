//! Keep geometry for the whole document, pixels only for the viewport.
use super::*;
use dux_quick::{
    image::{image::SIZE, image_base as im},
    item::{self, item as base},
    pointer::{Pointer, Wheel},
    rectangle,
    scene::{self, Input},
};
use dux_scene::{Color, Modifiers};
use model::search;
use navigation::nav;
use std::collections::BTreeMap;
class! {
    pub MULTI "PdfMultiPageView":item::ITEM,mod viewer{
        state: |_|Rc::new(View::default());
        props{
            DOC "document":Ty::Object("PdfDocument");
            SCALE "renderScale":Ty::Real=>Def::Num(1.);
            ROTATION "pageRotation":Ty::Real;
            PAGE "currentPage":Ty::Int,flag::READONLY;
            STATUS "currentPageRenderingStatus":Ty::Int,flag::READONLY;
            BACK "backEnabled":Ty::Bool,flag::READONLY;
            FORWARD "forwardEnabled":Ty::Bool,flag::READONLY;
            SEARCH "searchModel":Ty::Object("PdfSearchModel"),flag::READONLY;
            QUERY "searchString":Ty::String;
            SELECTED "selectedText":Ty::String,flag::READONLY;
        }
        methods{
            "goToPage"=>|o,a|{jump(o,a);Ok(Value::Undefined)};
            "goToLocation"=>|o,a|{jump(o,a);Ok(Value::Undefined)};
            "back"=>|o,_|{navigation::step(&navigator(o),-1);Ok(Value::Undefined)};
            "forward"=>|o,_|{navigation::step(&navigator(o),1);Ok(Value::Undefined)};
            "scaleToWidth"=>|o,a|{fit(o,a,false);Ok(Value::Undefined)};
            "scaleToPage"=>|o,a|{fit(o,a,true);Ok(Value::Undefined)};
            "resetScale"=>|o,_|{o.set(SCALE,1);Ok(Value::Undefined)};
            "selectAll"=>|o,_|{select(o,None);Ok(Value::Undefined)};
            "copySelectionToClipboard"=>|o,_|{copy(o,&o.string(SELECTED));Ok(Value::Undefined)};
            "searchBack"=>|o,_|{find(o,-1);Ok(Value::Undefined)};
            "searchForward"=>|o,_|{find(o,1);Ok(Value::Undefined)};
        }
    }
}
class! {pub SINGLE "PdfPageView":MULTI,mod single{}}
class! {pub SCROLL "PdfScrollablePageView":MULTI,mod scroll{}}
use viewer::*;
#[derive(Default)]
struct View {
    subscription: Subscription,
    source: RefCell<Rc<str>>,
    nav: RefCell<Option<WeakObj>>,
    offset: Cell<Point>,
    extent: Cell<Size>,
    positions: RefCell<Vec<Rect>>,
    visible: RefCell<BTreeMap<usize, Obj>>,
    marks: RefCell<Vec<Obj>>,
    selected: RefCell<Vec<Rect>>,
    press: Cell<Option<Point>>,
}
fn state(o: &Obj) -> &View {
    o.state().unwrap()
}
fn navigator(o: &Obj) -> Obj {
    state(o).nav.borrow().as_ref().unwrap().upgrade().unwrap()
}
fn swap(o: &Obj) -> bool {
    (o.num(ROTATION) as i32).rem_euclid(180) == 90
}
fn oriented(o: &Obj, s: Size) -> Size {
    if swap(o) { Size::new(s.h, s.w) } else { s }
}
fn fit(o: &Obj, a: &[Value], page: bool) {
    let Some(s) = source(o, DOC).and_then(|b| b.sizes.get(o.num(PAGE) as usize).copied()) else { return };
    let size = oriented(o, s);
    let factor = a.first().map_or_else(|| o.num(base::WIDTH), Value::number) / size.w;
    o.set(
        SCALE,
        if page { factor.min(a.get(1).map_or_else(|| o.num(base::HEIGHT), Value::number) / size.h) } else { factor },
    )
}
fn find(o: &Obj, d: i32) {
    let Some(m) = o.obj(SEARCH) else { return };
    let count = m.num(search::COUNT) as i32;
    if count > 0 {
        m.set(search::RESULT, (m.num(search::RESULT) as i32 + d).rem_euclid(count))
    }
}
fn jump(o: &Obj, a: &[Value]) {
    if index(a) < state(o).positions.borrow().len() {
        navigation::change(&navigator(o), a, true)
    }
}
fn refresh(o: &Obj) {
    let s = state(o);
    let source = o.obj(DOC).map_or_else(|| "".into(), |d| d.string(doc::SOURCE));
    if s.source.replace(source.clone()) != source && !o.is_class(&SINGLE) {
        o.set(SCALE, 1)
    }
    navigation::clear(&navigator(o), o.num(SCALE));
    for img in s.visible.take().into_values() {
        img.destroy()
    }
    s.offset.set(Point::default());
    s.selected.take();
    o.set(SELECTED, "");
    o.set_together(&[(PAGE, 0.into()), (BACK, false.into()), (FORWARD, false.into())]);
    layout(o)
}
impl Native for View {
    fn begin(&self, o: &Obj) {
        scene::set_input(o, &Interactions);
        scene::set_buttons(o, 1);
        o.set(base::CLIP, true);
        let n = Obj::of(o.engine(), &navigation::NAVIGATOR);
        n.set_parent(Some(o));
        self.nav.replace(Some(n.downgrade()));
        let weak = o.downgrade();
        n.on(nav::JUMPED, move |n, _| {
            let Some(o) = weak.upgrade() else { return };
            let s = state(&o);
            o.set_together(&[
                (PAGE, n.get(nav::PAGE)),
                (SCALE, n.get(nav::ZOOM)),
                (BACK, n.get(nav::BACK)),
                (FORWARD, n.get(nav::FORWARD)),
            ]);
            let pt = point(&n.get(nav::LOCATION));
            let pos = s.positions.borrow().get(o.num(PAGE) as usize).copied().unwrap_or_default();
            s.offset.set(Point::new(
                if pt.x == 0. { 0. } else { pos.x + pt.x * o.num(SCALE) },
                pos.y + pt.y * o.num(SCALE),
            ));
            show(&o)
        });
        let m = Obj::of(o.engine(), &model::SEARCH);
        m.set_parent(Some(o));
        o.set(SEARCH, m.clone());
        let weak = o.downgrade();
        m.on(SigId::changed(search::LINK), move |m, _| {
            if let Some(o) = weak.upgrade() {
                if let Some(l) = model::current(m) {
                    jump(&o, &[l.page.into(), Value::Point(l.point), o.get(SCALE)])
                }
                mark(&o)
            }
        });
        let weak = o.downgrade();
        m.on(SigId::changed(search::QUERY), move |m, _| {
            if let Some(o) = weak.upgrade() {
                o.set(QUERY, m.get(search::QUERY))
            }
        });
    }
    fn complete(&self, o: &Obj) {
        self.subscription.connect(o, DOC, refresh);
        let m = o.obj(SEARCH).unwrap();
        m.set(model::base::DOC, o.get(DOC));
        m.set(search::QUERY, o.get(QUERY));
        refresh(o)
    }
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == SCALE && (!v.number().is_finite() || v.number() <= 0.) {
            return None;
        }
        Some(v)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if !o.is_complete() {
            return;
        }
        match s {
            DOC => self.complete(o),
            QUERY => o.obj(SEARCH).unwrap().set(search::QUERY, o.get(QUERY)),
            SCALE | ROTATION | base::WIDTH | base::HEIGHT => {
                if s == SCALE {
                    let n = navigator(o);
                    navigation::change(&n, &[o.get(PAGE), n.get(nav::LOCATION), o.get(SCALE)], false)
                }
                layout(o)
            }
            PAGE => {
                self.selected.take();
                o.set(SELECTED, "");
                if let Some(m) = o.obj(SEARCH) {
                    m.set(search::PAGE, o.get(PAGE))
                }
                if o.is_class(&SCROLL) || o.is_class(&SINGLE) {
                    layout(o)
                }
            }
            _ => (),
        }
    }
}
fn layout(o: &Obj) {
    let s = state(o);
    let scale = o.num(SCALE);
    let mut width = o.num(base::WIDTH);
    let mut height = 0.;
    let mut rects = vec![];
    if let Some(doc) = source(o, DOC) {
        let single = o.is_class(&SINGLE) || o.is_class(&SCROLL);
        for (i, &size) in doc.sizes.iter().enumerate() {
            if single && i != o.num(PAGE) as usize {
                rects.push(Rect::new(0., height, 0., 0.));
                continue;
            }
            let size = oriented(o, size);
            rects.push(Rect::new(0., height, size.w * scale, size.h * scale));
            width = width.max(size.w * scale);
            height += size.h * scale + 6.;
        }
        for r in &mut rects {
            r.x = (width - r.w) / 2.
        }
    }
    s.extent.set(Size::new(width, (height - 6.).max(0.)));
    s.positions.replace(rects);
    show(o)
}
fn show(o: &Obj) {
    let s = state(o);
    let (w, h) = (o.num(base::WIDTH), o.num(base::HEIGHT));
    let extent = s.extent.get();
    let mut at = s.offset.get();
    at.x = at.x.clamp(0., (extent.w - w).max(0.));
    at.y = at.y.clamp(0., (extent.h - h).max(0.));
    s.offset.set(at);
    let visible = {
        let positions = s.positions.borrow();
        let start = positions.partition_point(|r| r.bottom() < at.y);
        positions
            .iter()
            .copied()
            .enumerate()
            .skip(start)
            .take_while(|(_, r)| r.y <= at.y + h)
            .filter(|(_, r)| !r.is_empty())
            .collect::<Vec<_>>()
    };
    let mut prev = s.visible.take();
    let mut next = BTreeMap::new();
    let mut status = 0.;
    for (i, r) in visible {
        let size = oriented(o, Size::new(r.w, r.h));
        let img = prev.remove(&i).unwrap_or_else(|| {
            let e = o.engine();
            let img = Obj::new(e, e.native_type(&page::PAGE_IMAGE), None);
            img.set_parent(Some(o));
            item::set_parent_item(&img, Some(o));
            img.set(im::FRAME, i);
            img.set(page::page_image::DOC, o.get(DOC));
            let weak = o.downgrade();
            img.on(SigId::changed(im::STATUS), move |img, _| {
                if let Some(o) = weak.upgrade()
                    && o.num(PAGE) == i as f64
                {
                    o.set(STATUS, img.get(im::STATUS))
                }
            });
            img
        });
        item::set_position(&img, Point::new(r.x + (r.w - size.w) / 2. - at.x, r.y + (r.h - size.h) / 2. - at.y));
        item::set_size(&img, size.w, size.h);
        img.set(base::ROTATION, o.get(ROTATION));
        // Limit the backing store independently of the displayed zoom.
        let factor = (8_000_000. / (size.w * size.h)).sqrt().min(1.).min(8192. / size.w.max(size.h));
        img.set(SIZE, Value::IntSize(Size::new((size.w * factor).round(), (size.h * factor).round())));
        img.mark_complete();
        if o.num(PAGE) == i as f64 {
            status = img.num(im::STATUS)
        }
        next.insert(i, img);
    }
    for img in prev.into_values() {
        img.destroy()
    }
    s.visible.replace(next);
    o.set(STATUS, status);
    mark(o)
}
fn mark(o: &Obj) {
    let s = state(o);
    for m in s.marks.take() {
        m.destroy()
    }
    let Some(search) = o.obj(SEARCH) else { return };
    let scale = o.num(SCALE);
    for (&i, img) in s.visible.borrow().iter() {
        let add = |r: Rect, color: Color| {
            let m = Obj::of(o.engine(), &rectangle::RECTANGLE);
            m.set_parent(Some(o));
            item::set_parent_item(&m, Some(img));
            m.set(rectangle::rect::COLOR, Value::Color(color));
            item::set_position(&m, Point::new(r.x * scale, r.y * scale));
            item::set_size(&m, r.w * scale, r.h * scale);
            s.marks.borrow_mut().push(m)
        };
        for r in model::highlights(&search, i) {
            add(r, Color::rgba(1., 0.78, 0., 0.4))
        }
        if i == o.num(PAGE) as usize {
            for &r in s.selected.borrow().iter() {
                add(r, Color::rgba(0.1, 0.5, 1., 0.4))
            }
        }
    }
}
fn select(o: &Obj, points: Option<(Point, Point)>) {
    let r =
        source(o, DOC).and_then(|b| b.text(o.num(PAGE) as usize).map(|t| t.range(points, None))).unwrap_or_default();
    state(o).selected.replace(r.lines);
    o.set(SELECTED, Value::str(r.text));
    mark(o)
}
fn hit(o: &Obj, e: &Pointer) -> Option<(usize, Point)> {
    for (&i, img) in state(o).visible.borrow().iter() {
        let p = e.at(img);
        if item::local_rect(img).contains(p) {
            return Some((i, Point::new(p.x / o.num(SCALE), p.y / o.num(SCALE))));
        }
    }
    None
}
struct Interactions;
impl Input for Interactions {
    fn wheel(&self, o: &Obj, w: &Wheel) -> bool {
        let s = state(o);
        let d = w.pixels.filter(|_| w.is_gesture()).unwrap_or(Point::new(w.angle.x / 3., w.angle.y / 3.));
        if w.modifiers & Modifiers::CONTROL.0 != 0 {
            o.set(SCALE, (o.num(SCALE) * 1.1_f64.powf(d.y / 40.)).clamp(0.05, 64.));
            return true;
        }
        let at = s.offset.get();
        s.offset.set(Point::new(at.x - d.x, at.y - d.y));
        show(o);
        let index = s.positions.borrow().partition_point(|r| r.bottom() <= s.offset.get().y);
        if index < s.positions.borrow().len() {
            o.set(PAGE, index);
            navigation::change(&navigator(o), &[index.into(), Value::Point(Point::default()), o.get(SCALE)], false);
            show(o)
        }
        true
    }
    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        let Some((i, p)) = hit(o, e) else { return false };
        o.set(PAGE, i);
        state(o).press.set(Some(p));
        select(o, Some((p, p)));
        true
    }
    fn moved(&self, o: &Obj, e: &Pointer) {
        if let Some(from) = state(o).press.get()
            && let Some((i, p)) = hit(o, e)
            && i == o.num(PAGE) as usize
        {
            select(o, Some((from, p)))
        }
    }
    fn released(&self, o: &Obj, e: &Pointer) {
        let Some(from) = state(o).press.take() else { return };
        if let Some((i, p)) = hit(o, e)
            && (p.x - from.x).hypot(p.y - from.y) < 4.
            && let Some(b) = source(o, DOC)
            && let Some(l) = b.links(i).into_iter().find(|l| l.rect.contains(p))
        {
            if l.page >= 0 {
                jump(o, &[l.page.into(), Value::Point(l.point), l.zoom.into()])
            } else if (l.url.starts_with("https://") || l.url.starts_with("http://") || l.url.starts_with("mailto:"))
                && let Some(platform) = host::platform(o.engine())
            {
                platform.open_url(&l.url);
            }
        }
    }
    fn canceled(&self, o: &Obj) {
        state(o).press.take();
    }
}
