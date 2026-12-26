use super::*;
use dux_engine::{
    Atom,
    model::{Change, Model, Watcher, Watchers},
    models::index as idx,
};
use std::sync::atomic::{AtomicBool, Ordering};

class! {
    pub PAGES "PdfPageModel":dux_engine::builtin::QT_OBJECT, mod pages{
        state: |o|Rc::new(Rows::new(o));
        methods{
            "index"=>idx::make;
            "hasIndex"=>idx::has;
            "rowCount"=>|o,_|Ok(rows(o).count().into());
            "columnCount"=>|_,_|Ok(1.into());
            "data"=>idx::data;
        }
    }
}
class! {
    pub MODEL "PdfModel":PAGES, mod base{
        props{DOC "document":Ty::Object("PdfDocument");}
        methods{"setDocument"=>|o,a|{o.set(base::DOC,arg(a,0));Ok(Value::Undefined)};}
    }
}
class! {
    pub LINKS "PdfLinkModel":MODEL,mod links{
        props{PAGE "page":Ty::Int;}
        methods{"setPage"=>|o,a|{o.set(links::PAGE,arg(a,0));Ok(Value::Undefined)};}
        enums{"Role"{Link=256,Rectangle=257,Url=258,Page=259,Location=260,Zoom=261,NRoles=262}}
    }
}
class! {
    pub BOOKMARKS "PdfBookmarkModel":MODEL,mod bookmarks{
        enums{"Role"{Title=256,Level=257,Page=258,Location=259,Zoom=260,NRoles=261}}
    }
}
class! {
    pub SEARCH "PdfSearchModel":MODEL,mod search{
        props{
            QUERY "searchString":Ty::String;
            COUNT "count":Ty::Int,flag::READONLY;
            STATUS "status":Ty::Enum("Status"),flag::READONLY;
            PAGE "currentPage":Ty::Int;
            RESULT "currentResult":Ty::Int;
            LINK "currentResultLink":Ty::Var,flag::READONLY;
            ON_PAGE "currentPageBoundingPolygons":Ty::Array,flag::READONLY;
            BOUNDS "currentResultBoundingPolygons":Ty::Array,flag::READONLY;
            RECT "currentResultBoundingRect":Ty::Rect,flag::READONLY;
        }
        methods{
            "setSearchString"=>|o,a|{o.set(search::QUERY,arg(a,0));Ok(Value::Undefined)};
            "boundingPolygonsOnPage"=>|o,a|Ok(rows(o).polygons(index(a)));
        }
        enums{
            "Status"{Null=0,Searching=1,Finished=2}
            "Role"{Page=256,IndexOnPage=257,Location=258,ContextBefore=259,ContextAfter=260,NRoles=261}
        }
    }
}
use search::*;

pub fn polygons(rects: impl Iterator<Item = Rect>) -> Value {
    Value::Array(Rc::new(
        rects
            .map(|r| {
                Value::Array(Rc::new(vec![
                    Value::Point(Point::new(r.x, r.y)),
                    Value::Point(Point::new(r.right(), r.y)),
                    Value::Point(Point::new(r.right(), r.bottom())),
                    Value::Point(Point::new(r.x, r.bottom())),
                ]))
            })
            .collect(),
    ))
}
pub fn value(o: &Obj, l: &Link) -> Value {
    let js = o.engine().js();
    let url = if l.url.is_empty() { format!("page {}", l.page + 1) } else { l.url.clone() };
    let weak = o.downgrade();
    let to_string = js.with(|ctx| {
        let text = url.clone();
        let f = ctx.local_fn("toString", move |ctx, _| Ok(ctx.string(&text))).unwrap();
        js.from_js(ctx, f)
    });
    let copy_link = js.with(|ctx| {
        let f = ctx
            .local_fn("copyToClipboard", move |ctx, _| {
                if let Some(o) = weak.upgrade() {
                    copy(&o, &url)
                }
                Ok(ctx.string(""))
            })
            .unwrap();
        js.from_js(ctx, f)
    });
    js.object(&[
        ("valid", (l.page >= 0).into()),
        ("page", l.page.into()),
        ("location", Value::Point(l.point)),
        ("zoom", l.zoom.into()),
        ("url", Value::Url(l.url.as_str().into())),
        ("contextBefore", Value::str(&l.before)),
        ("contextAfter", Value::str(&l.after)),
        ("rectangles", Value::Array(Rc::new(if l.rect.is_empty() { vec![] } else { vec![Value::rect(l.rect)] }))),
        ("toString", to_string),
        ("copyToClipboard", copy_link),
    ])
}
#[derive(PartialEq)]
enum Kind {
    Pages,
    Links,
    Bookmarks,
    Search,
}
struct Rows {
    owner: WeakObj,
    kind: Kind,
    subscription: Subscription,
    watchers: Watchers,
    pages: RefCell<Option<Arc<Book>>>,
    items: RefCell<Vec<Link>>,
    cancel: RefCell<Arc<AtomicBool>>,
}
fn rows(o: &Obj) -> &Rows {
    o.state().unwrap()
}
pub fn pages(doc: &Obj, pdf: Option<Arc<Book>>) {
    if let Some(model) = doc.obj(doc::MODEL) {
        let s = rows(&model);
        s.pages.replace(pdf);
        s.watchers.tell(&Change::Reset)
    }
}
pub fn current(o: &Obj) -> Option<Link> {
    rows(o).items.borrow().get(o.num(RESULT) as usize).cloned()
}
pub fn highlights(o: &Obj, page: usize) -> Vec<Rect> {
    rows(o).items.borrow().iter().filter(|l| l.page == page as i32).map(|l| l.rect).collect()
}
impl Rows {
    fn new(o: &Obj) -> Self {
        let kind = if o.is_class(&LINKS) {
            Kind::Links
        } else if o.is_class(&BOOKMARKS) {
            Kind::Bookmarks
        } else if o.is_class(&SEARCH) {
            Kind::Search
        } else {
            Kind::Pages
        };
        Self {
            owner: o.downgrade(),
            kind,
            subscription: Subscription::default(),
            watchers: Watchers::default(),
            pages: RefCell::default(),
            items: RefCell::default(),
            cancel: RefCell::default(),
        }
    }
    fn names(&self) -> &'static [&'static str] {
        match self.kind {
            Kind::Pages => &["label", "pointSize"],
            Kind::Links => &["link", "rectangle", "url", "page", "location", "zoom"],
            Kind::Bookmarks => &["title", "level", "page", "location", "zoom"],
            Kind::Search => &["page", "indexOnPage", "location", "contextBefore", "contextAfter"],
        }
    }
    fn polygons(&self, page: usize) -> Value {
        polygons(self.items.borrow().iter().filter(|l| l.page == page as i32).map(|l| l.rect))
    }
    fn select(&self, o: &Obj) {
        let link = current(o);
        let l = link.as_ref();
        o.set_together(&[
            (PAGE, l.map_or(0, |l| l.page).into()),
            (LINK, value(o, l.unwrap_or(&Link { page: -1, ..Default::default() }))),
            (BOUNDS, polygons(l.into_iter().map(|l| l.rect))),
            (RECT, Value::rect(l.map_or(Rect::default(), |l| l.rect))),
            (ON_PAGE, self.polygons(l.map_or(0, |l| l.page as usize))),
        ]);
    }
    fn refresh(o: &Obj) {
        let s = rows(o);
        let doc = source(o, base::DOC);
        let items = match s.kind {
            Kind::Pages => return,
            Kind::Links => doc.map_or_else(Vec::new, |b| b.links(page_index(o.num(links::PAGE)))),
            Kind::Bookmarks => doc.map_or_else(Vec::new, |b| b.bookmarks()),
            Kind::Search => {
                let query = o.string(QUERY).to_string();
                let cancel = Arc::new(AtomicBool::new(false));
                s.cancel.replace(cancel.clone()).store(true, Ordering::Relaxed);
                s.items.borrow_mut().clear();
                o.set_together(&[
                    (COUNT, 0.into()),
                    (RESULT, 0.into()),
                    (STATUS, if doc.is_some() && !query.is_empty() { 1.into() } else { 0.into() }),
                ]);
                s.select(o);
                s.watchers.tell(&Change::Reset);
                let Some(doc) = doc.filter(|_| !query.is_empty()) else { return };
                let guard = cancel.clone();
                let reply = worker::reply(o, move |o, results| {
                    if guard.load(Ordering::Relaxed) {
                        return;
                    }
                    let s = rows(o);
                    s.items.replace(results);
                    o.set(COUNT, s.count());
                    s.select(o);
                    s.watchers.tell(&Change::Reset);
                    if !guard.load(Ordering::Relaxed) {
                        o.set(STATUS, 2)
                    }
                });
                worker::submit(move || {
                    let mut results = vec![];
                    for i in 0..doc.sizes.len() {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let _ = catch_unwind(AssertUnwindSafe(|| {
                            if let Some(text) = doc.text(i) {
                                text.search(i, &query, &mut results)
                            }
                        }));
                    }
                    reply(results);
                });
                return;
            }
        };
        s.items.replace(items);
        s.watchers.tell(&Change::Reset)
    }
}
impl Native for Rows {
    fn as_model(&self) -> Option<&dyn Model> {
        Some(self)
    }
    fn complete(&self, o: &Obj) {
        if self.kind != Kind::Pages {
            self.subscription.connect(o, base::DOC, Self::refresh);
            Self::refresh(o)
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if !o.is_complete() || self.kind == Kind::Pages {
            return;
        }
        if s == base::DOC {
            self.complete(o)
        } else if (self.kind == Kind::Links && s == links::PAGE) || (self.kind == Kind::Search && s == QUERY) {
            Self::refresh(o)
        } else if self.kind == Kind::Search {
            if s == RESULT {
                self.select(o)
            }
            if s == PAGE {
                o.set(ON_PAGE, self.polygons(page_index(o.num(PAGE))))
            }
        }
    }
    fn leaving(&self, _: &Obj) {
        self.cancel.borrow().store(true, Ordering::Relaxed);
        self.subscription.clear()
    }
}
impl Model for Rows {
    fn count(&self) -> usize {
        self.pages.borrow().as_ref().map_or_else(|| self.items.borrow().len(), |b| b.sizes.len())
    }
    fn roles(&self) -> Vec<Atom> {
        self.names().iter().map(|s| Atom::new(s)).collect()
    }
    fn data(&self, row: usize, role: Atom) -> Value {
        let key = role.str();
        if self.kind == Kind::Pages {
            let pages = self.pages.borrow();
            let Some(b) = pages.as_ref().filter(|b| row < b.sizes.len()) else { return Value::Undefined };
            return match key {
                "label" | "display" => Value::str(&b.labels[row]),
                "pointSize" => Value::Size(b.sizes[row]),
                _ => Value::Undefined,
            };
        }
        let items = self.items.borrow();
        let Some(l) = items.get(row) else { return Value::Undefined };
        match key {
            "display" if self.kind == Kind::Search => Value::str(format!("{}<b>{}</b>{}", l.before, l.title, l.after)),
            "display" if self.kind == Kind::Links => Value::str(&l.url),
            "display" | "title" => Value::str(&l.title),
            "page" => l.page.into(),
            "location" => Value::Point(l.point),
            "zoom" => l.zoom.into(),
            "rectangle" => Value::rect(l.rect),
            "level" => l.level.into(),
            "indexOnPage" => l.index.into(),
            "contextBefore" => Value::str(&l.before),
            "contextAfter" => Value::str(&l.after),
            "url" => Value::Url(l.url.as_str().into()),
            "link" => self.owner.upgrade().map_or(Value::Undefined, |o| value(&o, l)),
            _ => Value::Undefined,
        }
    }
    fn cell(&self, row: usize, col: usize, role: usize) -> Value {
        if col != 0 {
            return Value::Undefined;
        }
        if role == 0 {
            return self.data(row, Atom::new("display"));
        }
        role.checked_sub(256)
            .and_then(|i| self.names().get(i))
            .map_or(Value::Undefined, |s| self.data(row, Atom::new(s)))
    }
    fn watch(&self, w: &Watcher) {
        self.watchers.add(w)
    }
}
