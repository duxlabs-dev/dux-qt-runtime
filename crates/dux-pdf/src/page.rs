use super::*;
use dux_quick::image::{
    self,
    image::SIZE,
    image_base::{COUNT, FRAME, PROGRESS, STATUS},
};
use std::sync::atomic::{AtomicBool, Ordering};

class! {
    pub PAGE_IMAGE "PdfPageImage":image::IMAGE,mod page_image{
        state: |_| Rc::new(Page::default());
        props{DOC "document":Ty::Object("PdfDocument");}
    }
}
#[derive(Default)]
struct Page {
    requested: Cell<Size>,
    subscription: Subscription,
    cancel: RefCell<Arc<AtomicBool>>,
}
impl Native for Page {
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == SIZE
            && let Value::IntSize(size) = v
        {
            self.requested.set(size)
        }
        Some(v)
    }
    fn begin(&self, o: &Obj) {
        image::use_external_frames(o)
    }
    fn complete(&self, o: &Obj) {
        self.subscription.connect(o, page_image::DOC, render);
        render(o)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if o.is_complete() {
            match s {
                page_image::DOC => self.complete(o),
                FRAME | SIZE => render(o),
                _ => (),
            }
        }
    }
    fn leaving(&self, _: &Obj) {
        self.cancel.borrow().store(true, Ordering::Relaxed);
        self.subscription.clear()
    }
}
fn render(o: &Obj) {
    let cancel = Arc::new(AtomicBool::new(false));
    o.state::<Page>().unwrap().cancel.replace(cancel.clone()).store(true, Ordering::Relaxed);
    let Some(doc) = source(o, page_image::DOC) else {
        image::set_external_frame(o, None);
        o.set_together(&[(STATUS, 0.into()), (COUNT, 0.into()), (PROGRESS, 0.into())]);
        return;
    };
    let i = o.num(FRAME) as usize;
    let count = doc.sizes.len();
    let size = o.state::<Page>().unwrap().requested.get();
    if let Some(owner) = o.obj(page_image::DOC) {
        o.set(image::image_base::SOURCE, owner.get(doc::SOURCE))
    }
    o.set_together(&[(STATUS, 2.into()), (PROGRESS, 0.into())]);
    let guard = cancel.clone();
    let reply = worker::reply(o, move |o, pixels: Option<dux_scene::Pixels>| {
        if guard.load(Ordering::Relaxed) {
            return;
        }
        let status = if pixels.is_some() { 1 } else { 3 };
        if size == Size::default()
            && let Some(p) = &pixels
        {
            let v = Value::IntSize(Size::new(p.width.into(), p.height.into()));
            if !o.get(SIZE).same(&v) {
                o.set_quiet(SIZE, v);
                o.announce(SIZE)
            }
        }
        if guard.load(Ordering::Relaxed) {
            return;
        }
        image::set_external_frame(o, pixels.map(Rc::new));
        if !guard.load(Ordering::Relaxed) {
            o.set_together(&[(COUNT, count.into()), (PROGRESS, 1.into()), (STATUS, status.into())])
        }
    });
    worker::submit(move || {
        reply(if cancel.load(Ordering::Relaxed) {
            None
        } else {
            catch_unwind(AssertUnwindSafe(|| doc.raster(i, size))).ok().flatten()
        })
    })
}

class! {
    pub SELECTION "PdfSelection":dux_engine::builtin::QT_OBJECT,mod sel{
        state: |_|Rc::new(Selection::default());
        props{
            DOC "document":Ty::Object("PdfDocument");
            PAGE "page":Ty::Int;
            SCALE "renderScale":Ty::Real=>Def::Num(1.);
            FROM "from":Ty::Point;
            TO "to":Ty::Point;
            HOLD "hold":Ty::Bool;
            TEXT "text":Ty::String,flag::READONLY;
            GEOMETRY "geometry":Ty::Array,flag::READONLY;
        }
        notify {
            "selectedAreaChanged" => "geometry";
        }
        methods{
            "clear"=>|o,_|{show(o,Range::default());Ok(Value::Undefined)};
            "selectAll"=>|o,_|{select(o,true);Ok(Value::Undefined)};
            "copyToClipboard"=>|o,_|{copy(o,&o.string(sel::TEXT));Ok(Value::Undefined)};
            "inputMethodQuery"=>|o,a|Ok(match arg(a,0).number() as i32{32|16=>o.get(sel::TEXT),_=>Value::Undefined});
        }
    }
}
use sel::*;
#[derive(Default)]
struct Selection(Subscription);
impl Native for Selection {
    fn complete(&self, o: &Obj) {
        self.0.connect(o, DOC, |o| select(o, false));
        select(o, false)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if !o.is_complete() {
            return;
        }
        if s == DOC {
            self.complete(o)
        } else if s == PAGE || ((FROM..=HOLD).contains(&s) && !o.flag(HOLD)) {
            select(o, false)
        }
    }
}
#[derive(Default)]
pub struct Range {
    pub text: String,
    pub lines: Vec<Rect>,
    start: usize,
    end: usize,
}
impl backend::Text {
    fn pos(&self, p: Point) -> usize {
        self.text
            .char_indices()
            .map(|(i, _)| i)
            .min_by(|&a, &b| {
                let dist = |i: usize| {
                    let r = self.bounds[i];
                    (p.y - r.y - r.h / 2.).abs() * 10. + (p.x - r.x).abs()
                };
                dist(a).total_cmp(&dist(b))
            })
            .map_or(0, |i| {
                let r = self.bounds[i];
                if p.x > r.x + r.w / 2. { i + self.text[i..].chars().next().unwrap().len_utf8() } else { i }
            })
    }
    pub fn range(&self, points: Option<(Point, Point)>, indices: Option<(usize, usize)>) -> Range {
        let (a, b) = if let Some((from, to)) = points {
            (self.pos(from), self.pos(to))
        } else if let Some((start, len)) = indices {
            let offset = |n| self.text.char_indices().nth(n).map_or(self.text.len(), |(i, _)| i);
            (offset(start), offset(start.saturating_add(len)))
        } else {
            (0, self.text.len())
        };
        let (start, end) = (a.min(b), a.max(b));
        let mut lines: Vec<Rect> = vec![];
        for &r in &self.bounds[start..end] {
            if let Some(last) = lines.last_mut()
                && (last.y - r.y).abs() < r.h * 0.6
            {
                *last = last.union(r)
            } else {
                lines.push(r)
            }
        }
        Range {
            text: self.text[start..end].into(),
            lines,
            start: self.text[..start].encode_utf16().count(),
            end: self.text[..end].encode_utf16().count(),
        }
    }
}
fn show(o: &Obj, r: Range) {
    o.set_together(&[(TEXT, Value::str(r.text)), (GEOMETRY, model::polygons(r.lines.into_iter()))]);
}
fn select(o: &Obj, all: bool) {
    let scale = o.num(SCALE).max(f64::EPSILON);
    let pt = |slot| {
        let p = point(&o.get(slot));
        Point::new(p.x / scale, p.y / scale)
    };
    let pair = (!all).then(|| (pt(FROM), pt(TO)));
    let range = if !all && o.get(FROM).same(&o.get(TO)) {
        Range::default()
    } else {
        source(o, DOC).and_then(|b| b.text(page_index(o.num(PAGE))).map(|t| t.range(pair, None))).unwrap_or_default()
    };
    show(o, range)
}
pub fn extract(o: &Obj, a: &[Value], all: bool) -> Value {
    let p = arg(a, 1);
    let q = arg(a, 2);
    let r = book(o)
        .and_then(|b| {
            b.text(index(a)).map(|t| {
                if all {
                    t.range(None, None)
                } else if matches!(p, Value::Point(_)) {
                    t.range(Some((point(&p), point(&q))), None)
                } else {
                    t.range(None, Some((p.number() as usize, q.number() as usize)))
                }
            })
        })
        .unwrap_or_default();
    let rect = r.lines.iter().copied().reduce(Rect::union).unwrap_or_default();
    o.engine().js().object(&[
        ("text", Value::str(&r.text)),
        ("valid", (!r.text.is_empty()).into()),
        ("startIndex", r.start.into()),
        ("endIndex", r.end.into()),
        ("bounds", model::polygons(r.lines.into_iter())),
        ("boundingRectangle", Value::rect(rect)),
    ])
}
