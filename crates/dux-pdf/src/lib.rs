//! Local PDF documents. Page rendering and indexing use immutable snapshots so a
//! source or password change can retire all prior work without waiting for it.
mod backend;
mod model;
mod navigation;
mod page;
#[cfg(test)]
mod tests;
mod view;

use backend::{Book, Link};
use dux_engine::{Engine, Native, Obj, SigId, Slot, Value, WeakObj, class, coerce::arg};
use dux_quick::{host, worker};
use dux_scene::{Point, Rect, Size};
use std::{
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::Arc,
};
use url::Url;

pub fn register(e: &Engine) {
    e.register(
        "QtQuick.Pdf",
        &["QtQuick"],
        &[
            ("PdfDocument", &DOCUMENT),
            ("PdfPageImage", &page::PAGE_IMAGE),
            ("PdfLinkModel", &model::LINKS),
            ("PdfSearchModel", &model::SEARCH),
            ("PdfBookmarkModel", &model::BOOKMARKS),
            ("PdfPageNavigator", &navigation::NAVIGATOR),
            ("PdfSelection", &page::SELECTION),
            ("PdfMultiPageView", &view::MULTI),
            ("PdfPageView", &view::SINGLE),
            ("PdfScrollablePageView", &view::SCROLL),
        ],
    )
}
fn index(a: &[Value]) -> usize {
    page_index(arg(a, 0).number())
}
fn page_index(page: f64) -> usize {
    usize::try_from(page as i32).unwrap_or(usize::MAX)
}
fn point(v: &Value) -> Point {
    if let Value::Point(p) = v { *p } else { Point::default() }
}
fn copy(o: &Obj, text: &str) {
    if let Some(p) = host::platform(o.engine()) {
        p.clipboard(dux_scene::ClipboardKind::Clipboard).set_text(text)
    }
}
fn book(o: &Obj) -> Option<Arc<Book>> {
    o.state::<Document>()?.book.borrow().clone()
}
fn source(o: &Obj, slot: Slot) -> Option<Arc<Book>> {
    book(&o.obj(slot)?)
}

#[derive(Default)]
struct Subscription(RefCell<Option<(WeakObj, u64)>>);
impl Subscription {
    fn connect(&self, o: &Obj, slot: Slot, refresh: fn(&Obj)) {
        self.clear();
        if let Some(doc) = o.obj(slot) {
            let weak = o.downgrade();
            let id = doc.on(SigId::changed(doc::STATUS), move |_, _| {
                if let Some(o) = weak.upgrade() {
                    refresh(&o)
                }
            });
            self.0.replace(Some((doc.downgrade(), id)));
        }
    }
    fn clear(&self) {
        if let Some((weak, id)) = self.0.take() {
            weak.disconnect(id);
        }
    }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        self.clear()
    }
}

class! {
    pub DOCUMENT "PdfDocument":dux_engine::builtin::QT_OBJECT,mod doc{
        state: |_|Rc::new(Document::default());
        props{
            SOURCE "source":Ty::Url;
            PASSWORD "password":Ty::String;
            STATUS "status":Ty::Enum("Status"),flag::READONLY|flag::VALUED;
            ERROR "error":Ty::String,flag::READONLY=>Def::Str("no error");
            COUNT "pageCount":Ty::Int,flag::READONLY|flag::VALUED;
            MODEL "pageModel":Ty::Object(""),flag::CONSTANT|flag::READONLY;
            WIDTH "maxPageWidth":Ty::Real,flag::READONLY;
            HEIGHT "maxPageHeight":Ty::Real,flag::READONLY;
            TITLE "title":Ty::String,flag::READONLY;
            AUTHOR "author":Ty::String,flag::READONLY;
            SUBJECT "subject":Ty::String,flag::READONLY;
            KEYWORDS "keywords":Ty::String,flag::READONLY;
            PRODUCER "producer":Ty::String,flag::READONLY;
            CREATOR "creator":Ty::String,flag::READONLY;
            CREATED "creationDate":Ty::Date,flag::READONLY;
            MODIFIED "modificationDate":Ty::Date,flag::READONLY;
        }
        signals{REQUIRED "passwordRequired";}
        methods{
            "pagePointSize"=>|o,a|Ok(Value::Size(book(o).and_then(|b|b.sizes.get(index(a)).copied()).unwrap_or(Size::new(-1.,-1.))));
            "pageLabel"=>|o,a|Ok(Value::str(book(o).and_then(|b|b.labels.get(index(a)).cloned()).unwrap_or_else(||(arg(a,0).number() as i64+1).to_string())));
            "pageIndexForLabel"=>|o,a|{
                let label=arg(a,0).text();
                Ok(book(o).and_then(|b|b.labels.iter().position(|v|v==&*label)).map_or(-1,|i|i as i32).into())
            };
            "getAllText"=>|o,a|Ok(page::extract(o,a,true));
            "getSelection"=>|o,a|Ok(page::extract(o,a,false));
            "getSelectionAtIndex"=>|o,a|Ok(page::extract(o,a,false));
        }
        enums{
            "Status"{Null=0,Loading=1,Ready=2,Unloading=3,Error=4}
            "Error"{None=0,Unknown=1,DataNotYetAvailable=2,FileNotFound=3,InvalidFileFormat=4,IncorrectPassword=5,UnsupportedSecurityScheme=6}
            "MetaDataField"{Title=0,Subject=1,Author=2,Keywords=3,Producer=4,Creator=5,CreationDate=6,ModificationDate=7}
            "PageModelRole"{Label=256,PointSize=257,NRoles=258}
        }
    }
}
#[derive(Default)]
struct Document {
    book: RefCell<Option<Arc<Book>>>,
    generation: Cell<u64>,
}
impl Native for Document {
    fn begin(&self, o: &Obj) {
        use doc::*;
        let pages = Obj::of(o.engine(), &model::PAGES);
        pages.set_parent(Some(o));
        o.set(MODEL, Value::Object(pages))
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        use doc::*;
        if s != SOURCE && !(s == PASSWORD && o.num(STATUS) == 4.) {
            return;
        }
        let url = o.string(SOURCE);
        let path = dux_quick::image::resolve(o, &url);
        let file =
            Url::parse(&path).ok().and_then(|u| dux_quick::local_path(&u)).filter(|p| !url.is_empty() && p.is_file());
        let id = o.engine().next_id();
        self.generation.set(id);
        let stale = || self.generation.get() != id || o.is_destroyed();
        if self.book.borrow().is_some() {
            o.set(STATUS, 3);
            if stale() {
                return;
            }
            self.book.take();
            model::pages(o, None);
            o.set_together(&[
                (COUNT, 0.into()),
                (WIDTH, 0.into()),
                (HEIGHT, 0.into()),
                (TITLE, Value::str("")),
                (AUTHOR, Value::str("")),
                (SUBJECT, Value::str("")),
                (CREATOR, Value::str("")),
                (PRODUCER, Value::str("")),
                (KEYWORDS, Value::str("")),
                (CREATED, Value::Date(f64::NAN)),
                (MODIFIED, Value::Date(f64::NAN)),
                (STATUS, 0.into()),
            ]);
        }
        if stale() {
            return;
        }
        let Some(file) = file else {
            if url.is_empty() {
                return o.set_together(&[(ERROR, Value::str("no error")), (STATUS, 0.into())]);
            }
            o.warn(&format!("Cannot open: {path}"));
            return o.set_together(&[(ERROR, Value::str("file not found")), (STATUS, 4.into())]);
        };
        o.set(STATUS, 1);
        if stale() {
            return;
        }
        let password = o.string(PASSWORD);
        match catch_unwind(AssertUnwindSafe(|| Book::open(&file, &password))).unwrap_or(Err("invalid file format")) {
            Err(error) => {
                o.set_together(&[(ERROR, Value::str(error)), (STATUS, 4.into())]);
                if error == "incorrect password" && !stale() {
                    o.emit(REQUIRED, &[])
                }
            }
            Ok(pdf) => {
                let pdf = Arc::new(pdf);
                let m = pdf.pdf.metadata();
                let string = |s: &Option<Box<[u8]>>| Value::str(backend::string(s.as_deref().unwrap_or_default()));
                let width = pdf.sizes.iter().map(|s| s.w).fold(0., f64::max);
                let height = pdf.sizes.iter().map(|s| s.h).fold(0., f64::max);
                self.book.replace(Some(pdf.clone()));
                model::pages(o, Some(pdf.clone()));
                if stale() {
                    return;
                }
                o.set_together(&[
                    (COUNT, pdf.sizes.len().into()),
                    (WIDTH, width.into()),
                    (HEIGHT, height.max(width).into()),
                    (TITLE, string(&m.title)),
                    (AUTHOR, string(&m.author)),
                    (SUBJECT, string(&m.subject)),
                    (CREATOR, string(&m.creator)),
                    (PRODUCER, string(&m.producer)),
                    (KEYWORDS, string(&m.keywords)),
                    (CREATED, Value::Date(m.creation_date.as_ref().map_or(f64::NAN, backend::time))),
                    (MODIFIED, Value::Date(m.modification_date.as_ref().map_or(f64::NAN, backend::time))),
                    (ERROR, Value::str("no error")),
                    (STATUS, 2.into()),
                ]);
            }
        }
    }
}
