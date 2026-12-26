//! `Item.grabToImage`: draws an item apart from its window, to show, save or drag.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Weak};

use dux_engine::{Engine, Error, Native, Obj, Value, WeakObj, builtin::QT_OBJECT, class};
use dux_scene::{Affine, Buffer, Cmd, Color, DisplayList, Frame, Pixels, Size};

use crate::decode::{self, Decoded};
use crate::host;
use crate::item::{self, item as i};
use crate::scene::{self, Scene};

type R = Result<Value, Error>;

pub(crate) const SCHEME: &str = "itemgrabber:";

class! {
    pub RESULT "QQuickItemGrabResult": QT_OBJECT, mod result {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Picture::default());
        props {
            IMAGE "image": Ty::Var, flag::READONLY | flag::CONSTANT;
            URL "url": Ty::Url, flag::READONLY | flag::CONSTANT;
        }
        signals { READY "ready"; }
        methods { "saveToFile" => save; }
    }
}

class! {
    /// What `image` is to QML: a value to hand to native code.
    pub IMAGE "QImage": QT_OBJECT, mod image {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Picture::default());
    }
}

#[derive(Default)]
struct Picture(RefCell<Option<Arc<Decoded>>>);

impl Native for Picture {}

/// Bytes of the pictures that something still has, if only garbage.
pub fn bytes(e: &Engine) -> usize {
    e.provided::<Grabbed>().map_or(0, |g| g.bytes())
}

/// The pixels of a grab's `image`.
pub fn pixels(o: &Obj) -> Option<Arc<Decoded>> {
    o.state::<Picture>()?.0.borrow().clone()
}

/// Asked for, and drawn with the next frame of the window.
pub(crate) struct Pending {
    item: WeakObj,
    /// Without one it is as large as it is by then.
    size: Option<Size>,
    done: Value,
}

/// Addresses live as long as someone has the picture.
#[derive(Default)]
struct Grabbed {
    last: Cell<u64>,
    all: RefCell<HashMap<String, Weak<Decoded>>>,
    /// Bytes that were still in use after the garbage was last collected for them.
    kept: Cell<usize>,
}

/// Bytes of pictures that may wait for the collector.
const WAITING: usize = 32 << 20;

impl Grabbed {
    fn bytes(&self) -> usize {
        self.all.borrow().values().filter_map(Weak::upgrade).map(|p| p.bytes()).sum()
    }

    /// To the collector a result is one small object, whatever its picture takes: a script that grabs often would fill
    /// the memory long before it runs by itself.
    fn collect(&self, e: &Engine) {
        if self.bytes() > WAITING.max(2 * self.kept.get()) {
            e.js().collect_garbage();
            self.kept.set(self.bytes());
        }
    }
}

pub(crate) fn find(e: &Engine, url: &str) -> Option<Arc<Decoded>> {
    e.provided::<Grabbed>()?.all.borrow().get(url)?.upgrade()
}

fn own_size(o: &Obj) -> Size {
    Size::new(o.num(i::WIDTH), o.num(i::HEIGHT))
}

pub(crate) fn method(o: &Obj, a: &[Value]) -> R {
    let no = |why: &str| {
        o.warn(&format!("grabToImage: {why}"));
        Ok(Value::Bool(false))
    };
    let target = match a {
        [_] => Size::default(),
        [_, Value::Size(s) | Value::IntSize(s)] => *s,
        [_, _] => {
            let text = "Passing incompatible arguments to C++ functions from JavaScript is not allowed.";
            return Err(Error::new(text));
        }
        _ => {
            let text = "Unable to determine callable overload.  Candidates are:\n    grabToImage(QJSValue)\n    \
                        grabToImage(QJSValue,QSize)";
            return Err(Error::new(text));
        }
    };
    if !o.engine().js().is_function(&a[0]) {
        return no("'callback' is not a function");
    }
    let Some(scene) = scene::of(o) else { return no("item is not attached to a window") };
    if !scene.is_visible() {
        return no("item's window is not visible");
    }
    let size = (target.w >= 0.5 && target.h >= 0.5).then_some(target);
    let own = own_size(o);
    if size.is_none() && (own.w < 1.0 || own.h < 1.0) {
        let (w, h) = (own.w.trunc(), own.h.trunc());
        return no(&format!("item's width and/or height are less than 1: QSize({w}, {h})"));
    }
    scene.0.grabs.borrow_mut().push(Pending { item: o.downgrade(), size, done: a[0].clone() });
    scene.client().request_frame();
    Ok(Value::Bool(true))
}

/// External textures in the frame can change before the callback runs.
pub(crate) fn run(s: &Scene) {
    for p in s.0.grabs.take() {
        let Some(o) = p.item.upgrade() else { continue };
        o.engine().provided_or(Grabbed::default).collect(o.engine());
        let frame = picture(&o, p.size, s.scale());
        let drawn = draw(&o, &frame, s.scale()).map(Arc::new);
        let e = o.engine().clone();
        e.later(move || {
            if !o.is_destroyed() {
                deliver(&o, drawn, &p.done);
            }
        });
    }
}

/// What a window shows now where an item is, without waiting for a frame.
pub fn shown(o: &Obj) -> Result<Pixels, String> {
    let platform = host::platform(o.engine()).ok_or("nothing draws")?;
    let scene = scene::of(o).ok_or("the item is in no window")?;
    let whole = platform.render(&scene.draw(), 1.0)?;
    let at = item::to_scene(o).map_rect(item::local_rect(o));
    let within = |n: f64, limit: u32| n.round().clamp(0.0, f64::from(limit)) as usize;
    let (left, right) = (within(at.x, whole.width), within(at.right(), whole.width));
    let (top, bottom) = (within(at.y, whole.height), within(at.bottom(), whole.height));
    let row = whole.width as usize * 4;
    let mut rgba = Buffer::zeroed((bottom - top) * (right - left) * 4);
    for (y, to) in (top..bottom).zip(rgba.chunks_exact_mut(((right - left) * 4).max(1))) {
        to.copy_from_slice(&whole.rgba[y * row + left * 4..y * row + right * 4]);
    }
    Ok(Pixels { width: (right - left) as u32, height: (bottom - top) as u32, rgba })
}

/// Writes pixels in the format the name of the file asks for.
pub fn save_pixels(p: &Pixels, name: &str) -> Result<(), String> {
    decode::save(p, &decode::target(name)?)
}

fn picture(o: &Obj, target: Option<Size>, scale: f64) -> Frame {
    let own = own_size(o);
    let size = target.unwrap_or(own);
    let whole = |v: f64| (v * scale).round().max(1.0) / scale;
    let size = Size::new(whole(size.w), whole(size.h));
    let transform = Affine::scale(size.w / own.w.max(1.0), size.h / own.h.max(1.0));
    let cmds = vec![Cmd::Save { transform, opacity: 1.0 }, Cmd::List(item::tree(o)), Cmd::Restore];
    Frame { list: Rc::new(DisplayList { cmds }), size, clear: Color::TRANSPARENT }
}

fn draw(o: &Obj, frame: &Frame, scale: f64) -> Result<Decoded, String> {
    let platform = host::platform(o.engine()).ok_or("nothing draws")?;
    Decoded::snapshot(platform.snapshot(frame, scale)?)
}

fn deliver(o: &Obj, drawn: Result<Arc<Decoded>, String>, done: &Value) {
    let e = o.engine();
    let r = Obj::of(e, &RESULT);
    match drawn {
        Ok(picture) => fill(&r, picture),
        Err(why) => {
            o.warn(&format!("grabToImage: {why}"));
            r.set_quiet(result::IMAGE, Value::Null);
        }
    }
    r.emit(result::READY, &[]);
    e.run(done, &Value::Undefined, &[Value::Object(r)]);
}

fn fill(r: &Obj, picture: Arc<Decoded>) {
    let grabbed = r.engine().provided_or(Grabbed::default);
    // The previous frame may have let go of a picture since collection.
    grabbed.kept.set(grabbed.kept.get().min(grabbed.bytes()));
    let n = grabbed.last.get() + 1;
    grabbed.last.set(n);
    let url = format!("{SCHEME}#{n}");
    let mut all = grabbed.all.borrow_mut();
    all.retain(|_, p| p.strong_count() > 0);
    all.insert(url.clone(), Arc::downgrade(&picture));
    let image = Obj::of(r.engine(), &IMAGE);
    r.set_quiet(result::URL, Value::Url(url.into()));
    for o in [&image, r] {
        *o.state::<Picture>().expect("both keep one").0.borrow_mut() = Some(picture.clone());
    }
    r.set_quiet(result::IMAGE, Value::Object(image));
}

fn save(r: &Obj, a: &[Value]) -> R {
    let name = a.first().map(|v| v.text().to_string()).unwrap_or_default();
    let Ok(path) = decode::target(&name) else {
        r.warn(&format!("saveToFile can only save to a file on the local filesystem: {name}"));
        return Ok(Value::Bool(false));
    };
    let saved = pixels(r).and_then(|p| p.pixels(0)).is_some_and(|p| decode::save(&p, &path).is_ok());
    Ok(Value::Bool(saved))
}

#[test]
fn the_url_keeps_the_snapshot_after_the_result_goes() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Still(AtomicUsize);
    impl dux_scene::Snapshot for Still {
        fn size(&self) -> (u32, u32) {
            (2, 1)
        }
        fn bytes(&self) -> usize {
            16
        }
        fn pixels(self: Arc<Self>) -> Option<Arc<Pixels>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Some(Arc::new(Pixels { width: 2, height: 1, rgba: vec![255; 8].into() }))
        }
    }

    let image = crate::fixture::create("import QtQuick\nImage { cache: false }");
    let e = image.engine();
    let snap = Arc::new(Still(AtomicUsize::new(0)));
    let result = Obj::of(e, &RESULT);
    fill(&result, Arc::new(Decoded::snapshot(snap.clone()).unwrap()));
    let url = result.string(result::URL);
    image.set(crate::image::image_base::SOURCE, result.get(result::URL));
    let weak = result.downgrade();
    drop(result);
    e.js().collect_garbage();
    assert!(weak.upgrade().is_none());
    assert_eq!(bytes(e), 16);
    let shown = crate::image::still(find(e, &url).unwrap());
    assert_eq!(shown.size(), (2, 1));
    assert!(shown.snapshot().is_some());
    assert_eq!(snap.0.load(Ordering::Relaxed), 0);
    assert_eq!(crate::image::pixels(&image).unwrap().rgba.len(), 8);
    assert_eq!(snap.0.load(Ordering::Relaxed), 1);
}

#[test]
fn the_previous_frame_does_not_raise_the_collection_threshold() {
    struct Large;
    impl dux_scene::Snapshot for Large {
        fn size(&self) -> (u32, u32) {
            (2048, 2048)
        }
        fn bytes(&self) -> usize {
            32 << 20
        }
        fn pixels(self: Arc<Self>) -> Option<Arc<Pixels>> {
            None
        }
    }

    let item = crate::fixture::create("import QtQuick\nItem {}");
    let e = item.engine();
    let grabbed = e.provided_or(Grabbed::default);
    let hold = || {
        let picture = Arc::new(Decoded::snapshot(Arc::new(Large)).unwrap());
        fill(&Obj::of(e, &RESULT), picture.clone());
        picture
    };
    let previous = hold();
    let current = hold();
    grabbed.collect(e);
    assert_eq!(grabbed.kept.get(), previous.bytes() + current.bytes());
    drop(previous);
    let _next = hold();
    assert_eq!(grabbed.kept.get(), current.bytes());
}

#[test]
fn a_grab_has_the_units_of_its_window() {
    let item = crate::fixture::create("import QtQuick\nItem { width: 853; height: 533 }");
    let frame = picture(&item, Some(Size::new(853.0, 533.0)), 1.5);
    assert_eq!((frame.size.w * 1.5, frame.size.h * 1.5), (1280.0, 800.0));
    let Cmd::Save { transform, .. } = &frame.list.cmds[0] else { panic!("no transform") };
    assert!((transform.0[0] - 1.0).abs() < 0.01 && (transform.0[3] - 1.0).abs() < 0.01);
}
