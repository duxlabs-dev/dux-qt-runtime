//! Image loading, playback and texture coordinates.
use crate::{
    decode::{self, Decoded, Request},
    grab, host,
    item::{self, ITEM, Visual},
    worker,
};
use dux_engine::xhr::{Ticket, Transport};
use dux_engine::{Engine, Native, Obj, Slot, Value, class};
use dux_scene::{
    Affine, Cmd, Color, DisplayList, ImageCmd, Picture, Pixels, Rect, Sampling, Size, TextureSource, Wrap,
};
use item::item as base;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

class! {
    pub IMAGE_BASE "QQuickImageBase":ITEM,mod image_base{
        kind: Kind::Abstract("ImageBase is an abstract base class.");
        state: |_|Rc::new(State::default());
        fixed: ["implicitWidth", "implicitHeight"];
        props{
            STATUS "status":Ty::Enum("Status"),flag::READONLY;
            SOURCE "source":Ty::Url;
            PROGRESS "progress":Ty::Real,flag::READONLY;
            ASYNC "asynchronous":Ty::Bool;
            CACHE "cache":Ty::Bool=>Def::Bool(true);
            MIRROR "mirror":Ty::Bool;
            VERTICAL "mirrorVertically":Ty::Bool;
            RETAIN "retainWhileLoading":Ty::Bool;
            FRAME "currentFrame":Ty::Int;
            COUNT "frameCount":Ty::Int,flag::READONLY;
            COLOR_SPACE "colorSpace":Ty::Var;
        }
        enums{
            "Status"{Null=0,Ready=1,Loading=2,Error=3}
            "LoadPixmapOptions"{NoOption=0,HandleDPR=1,UseProviderOptions=2}
        }
    }
}
use image_base::*;
class! {
    pub IMAGE "Image":IMAGE_BASE,mod image{
        props{
            MODE "fillMode":Ty::Enum("FillMode");
            PW "paintedWidth":Ty::Real,flag::READONLY;
            PH "paintedHeight":Ty::Real,flag::READONLY;
            H "horizontalAlignment":Ty::Enum("HAlignment")=>Def::Num(4.);
            V "verticalAlignment":Ty::Enum("VAlignment")=>Def::Num(128.);
            SIZE "sourceSize":Ty::IntSize,flag::RESET;
            MIPMAP "mipmap":Ty::Bool;
            AUTO "autoTransform":Ty::Bool;
            CLIP "sourceClipRect":Ty::Rect;
        }
        signals{PAINTED "paintedGeometryChanged";}
        enums{
            "FillMode"{Stretch=0,PreserveAspectFit=1,PreserveAspectCrop=2,Tile=3,TileVertically=4,TileHorizontally=5,Pad=6}
            "HAlignment"{AlignLeft=1,AlignRight=2,AlignHCenter=4}
            "VAlignment"{AlignTop=32,AlignBottom=64,AlignVCenter=128}
        }
    }
}
class! {
    pub ANIMATED "AnimatedImage":IMAGE,mod animated{
        props{
            PLAY "playing":Ty::Bool=>Def::Bool(true);
            PAUSE "paused":Ty::Bool;
            SPEED "speed":Ty::Real=>Def::Num(1.);
            LOOPS "loops":Ty::Int=>Def::Num(-1.);
            FINISH "finishBehavior":Ty::Enum("FinishBehavior");
        }
        signals{FINISHED "finished";}
        notify {
            "frameChanged" => "currentFrame";
        }
        enums{"LoopParameters"{Infinite=-1} "FinishBehavior"{FinishAtInitialFrame=0,FinishAtFinalFrame=1}}
    }
}
pub(crate) mod border_image;
pub use border_image::{BORDER, border};

pub use crate::decode::forget;
pub use crate::decode::icon as decode_icon;

pub enum ImageData {
    Pixels(Pixels),
    Encoded(Vec<u8>),
}
pub type ImageReply = Box<dyn FnOnce(Result<ImageData, String>) + Send>;
/// Requests run on a worker. Return immediately via `done` or keep it for an asynchronous response.
/// Pixel results are premultiplied and at the requested device scale.
pub trait ImageProvider: Send + Sync {
    /// Use the shared request scheduler for HTTP providers.
    fn transport(self: Arc<Self>) -> Option<Arc<dyn Transport>> {
        None
    }
    /// Optional synchronous fast path for already available pixels. Never perform I/O here.
    fn ready(&self, _id: &str, _size: Size, _scale: f64) -> Option<Pixels> {
        None
    }
    fn request(&self, id: &str, size: Size, scale: f64, done: ImageReply);
}
/// Why there is no picture, in Qt's words.
fn complaint(o: &Obj, url: &str, why: &str) -> String {
    let url = percent_encoding::percent_decode_str(url).decode_utf8_lossy();
    if o.is_class(&ANIMATED) {
        return format!("Error Reading Animated Image File {url}");
    }
    if why.starts_with("no image provider") {
        return format!("Invalid image provider: {url}");
    }
    if let Some(answer) = why.strip_prefix("HTTP ") {
        let reason = answer.split_once(' ').map_or(answer, |(_, reason)| reason);
        return format!("Error transferring {url} - server replied: {reason}");
    }
    match why {
        decode::UNOPENED => format!("{why}: {url}"),
        decode::UNREADABLE => format!("Error decoding: {url}: {why}"),
        // The system's own words, without its number for them.
        _ => why.strip_prefix("io: ").and_then(|w| w.split(" (os error").next()).unwrap_or(why).into(),
    }
}
type Provider = (decode::ProviderId, Arc<dyn ImageProvider>);
#[derive(Default)]
struct Providers(RefCell<HashMap<String, Provider>>);
pub fn add_image_provider(e: &Engine, name: &str, p: Arc<dyn ImageProvider>) {
    e.provided_or(Providers::default).0.borrow_mut().insert(name.to_ascii_lowercase(), (decode::ProviderId::new(), p));
}
/// Receives the complete URL for HTTP and HTTPS sources.
pub fn set_network_provider(e: &Engine, p: Arc<dyn ImageProvider>) {
    add_image_provider(e, "@network", p)
}

pub fn resolve(o: &Obj, path: &str) -> String {
    let base = o.ctx().map(|c| c.doc().url().clone()).or_else(|| o.ty().object.as_ref().map(|(d, _)| d.url().clone()));
    base.map_or_else(|| path.to_owned(), |url| dux_engine::link::resolve_url(&url, path))
}
/// Of the window the item is in, or else the one it would come up with.
pub fn scale(o: &Obj) -> f64 {
    let ahead = || host::platform(o.engine()).map_or(1., |p| p.window_scale(None));
    crate::scene::of(o).map_or_else(ahead, |s| s.scale())
}

pub(crate) fn rescaled(o: &Obj) {
    if !o.is_complete() || !(o.is_class(&IMAGE) || o.is_class(&BORDER)) {
        return;
    }
    let s = state(o);
    if !s.suits(scale(o)) && !o.string(SOURCE).is_empty() {
        s.fetch(o, true)
    }
}

pub(crate) fn set_unscaled(o: &Obj) {
    state(o).unscaled.set(true)
}

fn fetch_grab(o: &Obj, r: &Request, apply: impl FnOnce(&Obj, ResultImage) + 'static) {
    if r.size != Size::default() {
        let text = "Ignoring sourceSize request for image url that came from grabToImage. Use the targetSize parameter of \
                    the grabToImage() function instead.";
        o.engine().warn(&dux_engine::Error::new(text));
    }
    if let Some(picture) = grab::find(o.engine(), &r.url) {
        return apply(o, Ok(picture));
    }
    o.set_together(&[(PROGRESS, 0.into()), (STATUS, 2.into())]);
    let me = o.downgrade();
    o.engine().later(move || {
        if let Some(o) = me.upgrade() {
            apply(&o, Err("Protocol \"itemgrabber\" is unknown".into()));
        }
    });
}

pub(crate) type ResultImage = Result<Arc<Decoded>, String>;

type Recipient = Box<dyn FnOnce(ResultImage)>;
struct Reading {
    key: Request,
    recipients: RefCell<Vec<Recipient>>,
}
#[derive(Default)]
struct Reads(RefCell<Vec<Weak<Reading>>>);

fn read_cached(o: &Obj, key: Request, apply: impl FnOnce(&Obj, ResultImage) + 'static) {
    let weak = o.downgrade();
    let recipient: Recipient = Box::new(move |result| {
        if let Some(o) = weak.upgrade() {
            apply(&o, result);
        }
    });
    let reads = o.engine().provided_or(Reads::default);
    let mut pending = reads.0.borrow_mut();
    pending.retain(|r| r.strong_count() != 0);
    if let Some(read) = pending.iter().filter_map(Weak::upgrade).find(|r| r.key == key) {
        read.recipients.borrow_mut().push(recipient);
        return;
    }
    let read = Rc::new(Reading { key: key.clone(), recipients: RefCell::new(vec![recipient]) });
    pending.push(Rc::downgrade(&read));
    drop(pending);
    let engine = o.engine().downgrade();
    let send = worker::reply_to_engine(o.engine(), move |result: ResultImage| {
        let read = Rc::into_inner(read).unwrap();
        for receive in read.recipients.into_inner() {
            receive(result.clone());
        }
        // A slow read may finish after the window has already settled.
        if let Ok(img) = result
            && img.lets_go()
            && Arc::strong_count(&img) == 2
            && let Some(host) = engine.upgrade().and_then(|e| e.provided::<host::Host>())
        {
            host.large_let_go();
        }
    });
    worker::submit(move || {
        let result = decode::file(&key).map(Arc::new);
        if let Ok(img) = &result {
            decode::remember(key, img.clone());
        }
        send(result);
    });
}

fn fetch(o: &Obj, r: Request, cache: bool, apply: impl FnOnce(&Obj, ResultImage) + 'static) {
    if r.url.starts_with(grab::SCHEME) {
        return fetch_grab(o, &r, apply);
    }
    let loading = |o: &Obj| o.set_together(&[(PROGRESS, 0.into()), (STATUS, 2.into())]);
    request(o, r, cache, !o.flag(ASYNC), loading, apply)
}

/// Gives the picture to `apply`: at once if it's there, else after `loading`. `now` takes one that a provider has ready.
pub(crate) fn request(
    o: &Obj,
    mut r: Request,
    cache: bool,
    now: bool,
    loading: impl FnOnce(&Obj),
    apply: impl FnOnce(&Obj, ResultImage) + 'static,
) {
    let provider = if let Some(url) = r.url.strip_prefix("image://") {
        Some(url.split_once('/').unwrap_or((url, "")))
    } else if r.url.starts_with("https://") || r.url.starts_with("http://") {
        Some(("@network", r.url.as_str()))
    } else {
        None
    };
    let provider = if let Some((name, id)) = provider {
        let Some((key, p)) = o
            .engine()
            .provided_or(Providers::default)
            .0
            .borrow()
            .get(&name.to_ascii_lowercase())
            .map(|(key, p)| (key.number(), p.clone()))
        else {
            apply(o, Err(format!("no image provider for {name}")));
            return;
        };
        r.provider = key;
        Some((p, id.to_owned()))
    } else {
        None
    };
    if cache && let Some(data) = decode::cached(&r) {
        apply(o, Ok(data));
        return;
    }
    if now
        && let Some((p, id)) = &provider
        && let Some(pixels) = p.ready(id, r.size, r.scale)
    {
        let result = Decoded::sized(pixels, r.scale).map(Arc::new);
        if cache && let Ok(img) = &result {
            decode::remember(r, img.clone())
        }
        apply(o, result);
        return;
    }
    loading(o);
    if cache && provider.is_none() {
        return read_cached(o, r, apply);
    }
    let transport = provider.as_ref().and_then(|(p, _)| p.clone().transport());
    let ticket = transport.as_ref().map(|_| Rc::new(Ticket::new(Some(o))));
    if let Some(t) = &ticket
        && let Some(s) = o.state::<State>()
    {
        s.network.replace(Rc::downgrade(t));
    }
    let keep = ticket.clone();
    let send = worker::reply(o, move |o, result| {
        let _keep = keep;
        apply(o, result)
    });
    let key = r.clone();
    let done = move |result: Result<Decoded, String>| {
        let result = result.map(Arc::new);
        if cache && let Ok(img) = &result {
            decode::remember(key, img.clone())
        }
        send(result);
    };
    if let (Some(t), Some(network)) = (ticket, transport) {
        let req = dux_engine::xhr::Request { url: r.url.clone(), method: "GET".into(), ..Default::default() };
        t.start(network, req, false, move |result| {
            match result {
                Ok(reply) if (200..300).contains(&reply.status) => {
                    // Only the three Quick workers decode. Keep this producer
                    // occupied until it hands the bytes over, so a backlog of
                    // URLs cannot turn into a backlog of large encoded images.
                    let (tx, rx) = std::sync::mpsc::channel();
                    worker::submit(move || {
                        let _ = tx.send(());
                        done(decode::keeping(&r, reply.body.into(), 1.));
                    });
                    let _ = rx.recv();
                }
                Ok(reply) => done(Err(format!("HTTP {} {}", reply.status, reply.reason))),
                Err(e) => done(Err(e)),
            }
        });
        return;
    }
    worker::submit(move || {
        if let Some((p, id)) = provider {
            p.request(
                &id,
                r.size,
                r.scale,
                Box::new(move |result| match result {
                    Ok(ImageData::Pixels(p)) => done(Decoded::sized(p, r.scale)),
                    Ok(ImageData::Encoded(data)) => worker::submit(move || done(decode::keeping(&r, data.into(), 1.))),
                    Err(e) => done(Err(e)),
                }),
            )
        } else {
            done(decode::file(&r))
        }
    })
}

/// Load what an `Image` with this source and source size would, for one that draws on its own. `apply` gets it at
/// once if it is there.
pub fn picture(o: &Obj, source: &str, size: Size, apply: impl FnOnce(&Obj, Result<Arc<Pixels>, String>) + 'static) {
    let url = resolve(o, source);
    let r = Request {
        url: url.clone(),
        size,
        scale: scale(o),
        auto: false,
        clip: Rect::default(),
        preserve_aspect: false,
        provider: 0,
        in_full: false,
        every_frame: false,
    };
    let taken = move |o: &Obj, result: ResultImage| {
        let pixels = result.and_then(|d| d.pixels(0).ok_or_else(|| decode::UNREADABLE.to_owned()));
        apply(o, pixels.map_err(|why| complaint(o, &url, &why)));
    };
    request(o, r, true, true, |_| {}, taken)
}

/// Lets go of the pixels of large SVGs that no item shows any more, such as the pattern of a wallpaper: the canvas it was
/// drawn into is gone, and the frozen [`ShaderEffectSource`](crate::texture) of that canvas only needs it for a new
/// texture. Also releases large images left in the cache before upload.
pub fn forget_drawings(e: &Engine) -> usize {
    let frames = e.provided_or(Frames::default);
    let shown: Vec<_> = frames.entries.borrow().values().filter_map(Weak::upgrade).collect();
    decode::forget_drawings() + shown.iter().map(|s| decode::forget_drawing(&s.data)).sum::<usize>()
}

/// A picture as it is drawn. Items that show the same one share it, and so its texture.
struct Shown {
    data: Arc<Decoded>,
    index: usize,
    /// Others may still need the pixels otherwise.
    alone: bool,
}

impl std::fmt::Debug for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (w, h) = self.size();
        write!(f, "Shown({w}x{h})")
    }
}

impl Picture for Shown {
    fn size(&self) -> (u32, u32) {
        let f = &self.data.frames[self.index];
        (f.width, f.height)
    }
    fn pixels(&self) -> Option<Arc<Pixels>> {
        self.data.pixels(self.index)
    }
    fn snapshot(&self) -> Option<&dyn dux_scene::Snapshot> {
        self.data.frames[self.index].snapshot.as_deref()
    }
    fn uploaded(&self) -> bool {
        self.alone && self.data.let_go()
    }
}

/// The first frame of one that isn't an item's.
pub(crate) fn still(data: Arc<Decoded>) -> Rc<dyn Picture> {
    Rc::new(Shown { data, index: 0, alone: false })
}

#[derive(Default)]
struct Frames {
    entries: RefCell<HashMap<(*const Decoded, usize), Weak<Shown>>>,
}

impl Frames {
    fn get(&self, data: &Arc<Decoded>, index: usize) -> Option<Rc<Shown>> {
        data.frames.get(index)?;
        let key = (Arc::as_ptr(data), index);
        let mut entries = self.entries.borrow_mut();
        // One that is alive keeps the address from being used again.
        if let Some(p) = entries.get(&key).and_then(Weak::upgrade) {
            return Some(p);
        }
        let shown = Rc::new(Shown { data: data.clone(), index, alone: true });
        if entries.len() == entries.capacity() {
            entries.retain(|_, f| f.strong_count() != 0);
        }
        entries.insert(key, Rc::downgrade(&shown));
        Some(shown)
    }
}

#[derive(Default)]
struct State {
    network: RefCell<Weak<Ticket>>,
    measuring: Cell<bool>,
    external: Cell<bool>,
    generation: Cell<u64>,
    requested: Cell<Size>,
    /// Whether it takes pictures pixel for pixel, whatever the screen's scale.
    unscaled: Cell<bool>,
    /// The scale of the window that it was loaded for.
    scale: Cell<f64>,
    data: RefCell<Option<Arc<Decoded>>>,
    /// Keeps the texture while the item is hidden, once that is all there is of the picture.
    held: RefCell<Option<Rc<Shown>>>,
    external_pixels: RefCell<Option<Rc<Pixels>>>,
    timer: Cell<u64>,
    loops: Cell<i32>,
}

fn let_go(o: &Obj, old: Option<Arc<Decoded>>) {
    if old.is_some_and(|old| old.is_large())
        && let Some(host) = o.engine().provided::<crate::host::Host>()
    {
        host.large_let_go()
    }
}

fn state(o: &Obj) -> &State {
    o.state().unwrap()
}
impl State {
    fn suits(&self, scale: f64) -> bool {
        let old = self.scale.get();
        if old == scale || old == 0. || self.unscaled.get() {
            return true;
        }
        let same_file = (old > 1.) == (scale > 1.);
        self.data.borrow().as_ref().is_some_and(|d| same_file && !d.sized)
    }
    fn load(&self, o: &Obj) {
        self.fetch(o, o.flag(RETAIN))
    }
    fn fetch(&self, o: &Obj, retain: bool) {
        if self.external.get() {
            return;
        }
        if let Some(old) = self.network.take().upgrade() {
            old.cancel();
        }
        let generation = o.engine().next_id();
        self.generation.set(generation);
        self.cancel(o);
        let source = o.string(SOURCE);
        if source.is_empty() {
            self.clear(o);
            if self.requested.get() == Size::default() {
                let slot = if o.is_class(&BORDER) { border::SIZE } else { image::SIZE };
                if !o.get(slot).same(&Value::IntSize(Size::default())) {
                    o.set_quiet(slot, Value::IntSize(Size::default()));
                    o.announce(slot);
                }
            }
            o.set_together(&[(PROGRESS, 0.into()), (STATUS, 0.into())]);
            return;
        }
        if !retain {
            // A replacement may take several frames. Its size replaces the old
            // one directly, even when the previous pixels must disappear now.
            self.discard_pixels(o);
        }
        self.scale.set(scale(o));
        let mut r = Request {
            url: resolve(o, &source),
            size: self.requested.get(),
            scale: if self.unscaled.get() { 1. } else { self.scale.get() },
            clip: Rect::default(),
            auto: false,
            preserve_aspect: o.is_class(&IMAGE) && matches!(o.num(image::MODE) as i32, 1 | 2),
            provider: 0,
            in_full: false,
            every_frame: o.is_class(&ANIMATED),
        };
        if o.is_class(&IMAGE) {
            r.auto = o.flag(image::AUTO);
            if let Value::Rect(c) = o.get(image::CLIP) {
                r.clip = *c
            }
        }
        let apply = move |o: &Obj, result: ResultImage| {
            let s = state(o);
            if generation != s.generation.get() {
                return;
            }
            match result {
                Ok(img) => {
                    let count = img.count;
                    let held = img.lets_go().then(|| o.engine().provided_or(Frames::default).get(&img, 0));
                    s.held.replace(held.flatten());
                    let_go(o, s.data.replace(Some(img)));
                    s.loops.set(0);
                    if o.is_class(&ANIMATED) && o.num(FRAME) as usize >= count {
                        o.set(FRAME, 0)
                    }
                    s.select(o);
                    if generation != s.generation.get() {
                        return;
                    }
                    if o.is_class(&ANIMATED) {
                        o.set(COUNT, count);
                        if generation != s.generation.get() {
                            return;
                        }
                        o.announce(FRAME);
                        if generation != s.generation.get() {
                            return;
                        }
                    }
                    if o.is_class(&BORDER) {
                        o.set(STATUS, 1);
                        if generation != s.generation.get() {
                            return;
                        }
                        o.set(PROGRESS, 1);
                    } else {
                        o.set_together(&[(PROGRESS, 1.into()), (STATUS, 1.into())]);
                    }
                    if generation == s.generation.get() {
                        o.set(COUNT, count as i32);
                        s.tick(o)
                    }
                }
                Err(e) => {
                    s.clear(o);
                    o.warn(&complaint(o, &resolve(o, &o.string(SOURCE)), &e));
                    o.set_together(&[(PROGRESS, 1.into()), (STATUS, 3.into())]);
                }
            }
        };
        if o.is_class(&BORDER) && r.url.split(['?', '#']).next().is_some_and(|s| s.ends_with(".sci")) {
            border_image::load(o, r, generation, apply);
        } else {
            fetch(o, r, o.flag(CACHE), apply);
        }
    }
    fn discard_pixels(&self, o: &Obj) {
        let_go(o, self.data.take());
        self.held.take();
        self.external_pixels.take();
        item::update(o);
    }
    fn clear(&self, o: &Obj) {
        self.discard_pixels(o);
        o.set(COUNT, 0);
        self.measure(o);
    }
    fn select(&self, o: &Obj) {
        let Some(data) = self.data.borrow().clone() else { return };
        let Some(p) = data.frames.get(data.shown(o.num(FRAME) as usize)) else { return };
        let size = Size::new(p.width.into(), p.height.into());
        if o.is_class(&BORDER) {
            o.set(border::SIZE, Value::IntSize(size))
        } else if self.requested.get() == Size::default() && !o.get(image::SIZE).same(&Value::IntSize(size)) {
            o.set_quiet(image::SIZE, Value::IntSize(size));
            o.announce(image::SIZE)
        }
        self.measure(o);
        item::update(o);
    }
    fn natural(&self) -> Size {
        if self.external.get() {
            return self
                .external_pixels
                .borrow()
                .as_ref()
                .map_or_else(Size::default, |p| Size::new(p.width.into(), p.height.into()));
        }
        let Some(data) = self.data.borrow().clone() else { return Size::default() };
        let p = &data.frames[0];
        Size::new(f64::from(p.width) / data.scale, f64::from(p.height) / data.scale)
    }
    fn measure(&self, o: &Obj) {
        let mut n = self.natural();
        if o.is_class(&IMAGE) && o.num(image::MODE) == 1. && !n.is_empty() {
            match (item::has_width(o), item::has_height(o)) {
                (true, false) => n.h = o.num(base::WIDTH) * n.h / n.w,
                (false, true) => n.w = o.num(base::HEIGHT) * n.w / n.h,
                _ => {}
            }
        }
        // The width and the height change one after the other. What is painted changes once.
        if self.measuring.replace(true) {
            return;
        }
        item::set_implicit_size(o, n.w, n.h);
        self.measuring.set(false);
        if o.is_class(&IMAGE) && !o.is_destroyed() {
            self.paint_size(o, true);
        }
    }
    fn paint_size(&self, o: &Obj, tell: bool) {
        let natural = self.natural();
        // As in Qt, fitting nothing leaves what there was.
        if o.num(image::MODE) == 1. && natural.is_empty() {
            return;
        }
        let r = destination(o, natural);
        if o.num(image::PW) == r.w && o.num(image::PH) == r.h {
            return;
        }
        o.set_together(&[(image::PW, r.w.into()), (image::PH, r.h.into())]);
        if tell {
            o.emit(image::PAINTED, &[]);
        }
    }
    fn cancel(&self, o: &Obj) {
        if let id @ 1..=u64::MAX = self.timer.take() {
            o.engine().cancel(id)
        }
    }
    fn tick(&self, o: &Obj) {
        self.cancel(o);
        if !o.is_class(&ANIMATED) || !o.flag(animated::PLAY) || o.flag(animated::PAUSE) || o.num(COUNT) < 2. {
            return;
        }
        let speed = o.num(animated::SPEED);
        if !speed.is_finite() || speed <= 0. {
            return;
        }
        let Some(data) = self.data.borrow().clone() else { return };
        let Some(frame) = data.frames.get(o.num(FRAME) as usize) else { return };
        let weak = o.downgrade();
        let d = std::time::Duration::from_secs_f64((frame.delay.as_secs_f64() / speed).clamp(0.001, 86400.));
        self.timer.set(o.engine().after(d, move || {
            let Some(o) = weak.upgrade() else { return };
            let s = state(&o);
            s.timer.set(0);
            let mut next = o.num(FRAME) + 1.;
            if next >= o.num(COUNT) {
                next = 0.;
                s.loops.set(s.loops.get() + 1);
                if o.num(animated::LOOPS) >= 0. && f64::from(s.loops.get()) >= o.num(animated::LOOPS) {
                    // The loop wraps before the playingChanged and finished handlers.
                    let generation = s.generation.get();
                    let last = o.num(COUNT) - 1.;
                    o.set_quiet(FRAME, 0);
                    s.select(&o);
                    o.set(animated::PLAY, false);
                    if generation != s.generation.get() || o.flag(animated::PLAY) {
                        return;
                    }
                    if o.num(animated::FINISH) == 1. {
                        o.set(FRAME, last);
                    }
                    o.emit(animated::FINISHED, &[]);
                    if generation == s.generation.get() {
                        o.announce(FRAME)
                    }
                    return;
                }
            }
            o.set(FRAME, next)
        }));
    }
}
impl Native for State {
    dux_engine::renew!();

    fn begin(&self, o: &Obj) {
        let size = if o.is_class(&BORDER) { border::SIZE } else { image::SIZE };
        o.set_quiet(size, Value::IntSize(Size::default()));
        item::set_visual(o, &Draw)
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        let own = o.is_class(&IMAGE) && s == image::SIZE;
        if own {
            o.set(s, Value::IntSize(Size::default()));
        }
        own
    }
    fn complete(&self, o: &Obj) {
        if o.is_class(&IMAGE) {
            self.paint_size(o, false);
        }
        self.load(o)
    }
    fn leaving(&self, o: &Obj) {
        if let Some(old) = self.network.take().upgrade() {
            old.cancel();
        }
        self.cancel(o)
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == image::SIZE
            && o.is_class(&IMAGE)
            && let Value::IntSize(size) = v
        {
            // A part that isn't given is as wide as the picture, which is still to come.
            let part = |n: f64| if n == -1. { 0. } else { n };
            let size = Size::new(part(size.w), part(size.h));
            self.requested.set(size);
            return Some(Value::IntSize(size));
        }
        if s == FRAME && (v.number() < 0. || (o.num(COUNT) > 0. && v.number() >= o.num(COUNT))) {
            return None;
        }
        Some(v)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if !o.is_complete() {
            return;
        }
        let img = o.is_class(&IMAGE);
        if img && s == image::SIZE {
            // Zoom and resize can request several resolutions before the first one arrives.
            self.fetch(o, true)
        } else if s == SOURCE || (img && matches!(s, image::AUTO | image::CLIP)) {
            self.load(o)
        } else if s == FRAME {
            self.select(o);
            self.tick(o)
        } else if s == COLOR_SPACE {
            o.warn("colorSpace conversion is unavailable")
        } else if o.is_class(&ANIMATED) && matches!(s, animated::PLAY | animated::PAUSE | animated::SPEED) {
            if s == animated::PLAY {
                self.loops.set(0);
                if !o.flag(s) {
                    o.set(animated::PAUSE, false)
                } else if o.num(COUNT) > 1. {
                    o.set(FRAME, 0);
                    if o.flag(s) {
                        o.set(FRAME, 1)
                    }
                }
            }
            self.tick(o)
        } else if matches!(s, base::WIDTH | base::HEIGHT | image::MODE) {
            self.measure(o);
            item::update(o)
        } else if matches!(s, MIRROR | VERTICAL | image::H | image::V | image::MIPMAP | border::H | border::V) {
            item::update(o)
        }
    }
}
fn destination(o: &Obj, n: Size) -> Rect {
    let mut r = item::local_rect(o);
    let (w, h) = (r.w, r.h);
    match o.num(image::MODE) as i32 {
        mode @ (1 | 2) if !n.is_empty() => {
            let wide = w / n.w > h / n.h;
            // The side that fits stays exact, or the rest of a division moves the picture by a whole pixel.
            (r.w, r.h) = if wide == (mode == 1) { (n.w * (h / n.h), h) } else { (w, n.h * (w / n.w)) };
        }
        6 => {
            r.w = n.w;
            r.h = n.h
        }
        _ => {}
    }
    r.x = align(w - r.w, o.num(image::H) as i32);
    r.y = align(h - r.h, o.num(image::V) as i32);
    if o.num(image::MODE) == 2. {
        if o.num(image::H) == 4. {
            r.x = (w - r.w) * 0.5;
        }
        if o.num(image::V) == 128. {
            r.y = (h - r.h) * 0.5;
        }
    }
    r
}
fn align(d: f64, a: i32) -> f64 {
    match a {
        1 | 32 => 0.,
        2 | 64 => d.ceil(),
        _ => (d / 2.).trunc(),
    }
}
/// An Image subclass that renders its own frames owns loading and status.
pub fn use_external_frames(o: &Obj) {
    state(o).external.set(true)
}
pub fn set_external_frame(o: &Obj, pixels: Option<Rc<Pixels>>) {
    let s = state(o);
    s.external_pixels.replace(pixels);
    s.measure(o);
    item::update(o)
}
/// Loads a picture that no item shows, as an image of its own.
pub(crate) fn load(e: &Engine, url: &str, size: Size) -> Obj {
    let o = Obj::of(e, &IMAGE);
    if size.w > 0.0 || size.h > 0.0 {
        o.set(image::SIZE, Value::IntSize(size));
    }
    o.set(SOURCE, Value::str(url));
    o
}
/// What an image shows with `scale` pixels to a unit, once it is loaded.
pub(crate) fn pixels_at(o: &Obj, scale: f64) -> Option<Rc<Pixels>> {
    let data = state(o).data.borrow().clone()?;
    let p = data.pixels(0)?;
    // A grab has the pixels of its window already.
    let by = if o.string(SOURCE).starts_with(grab::SCHEME) { 1. } else { scale / data.scale };
    let sized = |n: u32| ((f64::from(n) * by).round() as u32).max(1);
    let own = Pixels { width: p.width, height: p.height, rgba: p.rgba.clone() };
    Some(Rc::new(if by == 1. { own } else { decode::resize(own, sized(p.width), sized(p.height)) }))
}
/// The pixels of the frame an image shows.
pub fn pixels(o: &Obj) -> Option<Arc<Pixels>> {
    let data = o.state::<State>()?.data.borrow().clone()?;
    data.pixels(data.shown(o.stored_num(FRAME) as usize))
}
pub fn texture(o: &Obj) -> Option<(TextureSource, Sampling)> {
    let s = o.state::<State>()?;
    let source = if s.external.get() {
        TextureSource::Pixels(s.external_pixels.borrow().clone()?)
    } else {
        let data = s.data.borrow();
        let data = data.as_ref()?;
        let index = data.shown(o.stored_num(FRAME) as usize);
        TextureSource::Picture(o.engine().provided_or(Frames::default).get(data, index)?)
    };
    Some((
        source,
        Sampling {
            smooth: o.flag(base::SMOOTH),
            mipmap: o.is_class(&IMAGE) && o.flag(image::MIPMAP),
            ..Sampling::default()
        },
    ))
}
struct Draw;
impl Visual for Draw {
    fn paint(&self, o: &Obj, l: &mut DisplayList) {
        let Some((source, sampling)) = texture(o) else { return };
        let Some((width, height)) = source.size() else { return };
        let r = item::local_rect(o);
        if r.is_empty() {
            return;
        }
        let src = Rect::new(0., 0., width.into(), height.into());
        let mut cmd = ImageCmd { source, src, dst: r, sampling, radii: [0.; 4], tint: Color::WHITE };
        let (mx, my) = (o.flag(MIRROR), o.flag(VERTICAL));
        if mx || my {
            let t = Affine([
                if mx { -1. } else { 1. },
                0.,
                0.,
                if my { -1. } else { 1. },
                if mx { r.w } else { 0. },
                if my { r.h } else { 0. },
            ]);
            l.cmds.push(Cmd::Save { transform: t, opacity: 1. });
        }
        let n = state(o).natural();
        if o.is_class(&BORDER) {
            border_image::slices(o, l, &cmd, src.w / n.w)
        } else {
            let mode = o.num(image::MODE) as i32;
            let mut d = destination(o, n);
            // Qt keeps the unrounded painted size, but fits to whole device pixels.
            if mode == 1 {
                let k = scale(o);
                d.w = (d.w * k).round() / k;
                d.h = (d.h * k).round() / k;
            }
            cmd.dst = d.intersect(r);
            if !d.is_empty() {
                cmd.src = Rect::new(
                    (cmd.dst.x - d.x) * src.w / d.w,
                    (cmd.dst.y - d.y) * src.h / d.h,
                    cmd.dst.w * src.w / d.w,
                    cmd.dst.h * src.h / d.h,
                );
                if matches!(mode, 3 | 5) {
                    cmd.sampling.wrap_x = Wrap::Repeat;
                    cmd.src.x = -align(r.w - n.w, o.num(image::H) as i32) * src.w / n.w;
                    cmd.src.w = r.w * src.w / n.w;
                }
                if matches!(mode, 3 | 4) {
                    cmd.sampling.wrap_y = Wrap::Repeat;
                    cmd.src.y = -align(r.h - n.h, o.num(image::V) as i32) * src.h / n.h;
                    cmd.src.h = r.h * src.h / n.h;
                }
                l.cmds.push(Cmd::from(cmd));
            }
        }
        if mx || my {
            l.cmds.push(Cmd::Restore)
        }
    }
}

pub fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Image", &IMAGE), ("AnimatedImage", &ANIMATED), ("BorderImage", &BORDER)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::create;
    struct Icon;
    impl ImageProvider for Icon {
        fn request(&self, id: &str, _: Size, _: f64, done: ImageReply) {
            assert_eq!(id, "folder/open");
            done(Ok(ImageData::Pixels(Pixels { width: 8, height: 4, rgba: vec![255; 128].into() })))
        }
    }
    fn load(o: &Obj) {
        add_image_provider(o.engine(), "icon", Arc::new(Icon));
        o.set(SOURCE, Value::Url("image://icon/folder/open".into()));
        settle(o)
    }
    fn settle(o: &Obj) {
        for _ in 0..30_000 {
            o.engine().poll();
            if o.num(STATUS) == 1. {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("no picture")
    }
    #[test]
    fn resizing_keeps_the_picture_until_its_replacement_arrives() {
        let o = create("import QtQuick\nImage { asynchronous: true; cache: false }");
        load(&o);
        let painted = || {
            let mut list = DisplayList::default();
            Draw.paint(&o, &mut list);
            list.cmds.iter().any(|cmd| matches!(cmd, Cmd::Image(_)))
        };
        assert!(painted());
        for width in [16., 32.] {
            o.set(image::SIZE, Value::IntSize(Size::new(width, 8.)));
            assert_eq!(o.num(STATUS), 2.);
            assert!(painted());
        }
        settle(&o);
        assert!(painted());
        add_image_provider(o.engine(), "other", Arc::new(Icon));
        o.set(SOURCE, Value::Url("image://other/folder/open".into()));
        assert!(!painted());
        settle(&o);
    }

    #[test]
    fn changing_source_keeps_geometry_but_not_stale_pixels() {
        let o = create("import QtQuick\nImage { asynchronous: true; cache: false }");
        load(&o);
        add_image_provider(o.engine(), "second", Arc::new(Icon));
        o.set(SOURCE, Value::Url("image://second/folder/open".into()));
        assert_eq!(o.num(STATUS), 2.);
        assert!(texture(&o).is_none());
        assert_eq!(item::local_rect(&o), Rect::new(0., 0., 8., 4.));
        assert_eq!(o.num(COUNT), 1.);
        settle(&o);
        assert!(texture(&o).is_some());
        o.set(SOURCE, Value::Url("".into()));
        assert!(item::local_rect(&o).is_empty());
        assert_eq!(o.num(COUNT), 0.);
    }

    #[test]
    fn provider_crop_and_repeat() {
        let o = create(
            "import QtQuick\nImage{width:4;height:4;fillMode:Image.PreserveAspectCrop;horizontalAlignment:Image.AlignRight}",
        );
        load(&o);
        let mut l = DisplayList::default();
        Draw.paint(&o, &mut l);
        let Cmd::Image(cmd) = &l.cmds[0] else { panic!() };
        assert_eq!(cmd.src, Rect::new(4., 0., 4., 4.));
        o.set(image::MODE, 3);
        o.set(base::WIDTH, 24.);
        l.cmds.clear();
        Draw.paint(&o, &mut l);
        let Cmd::Image(cmd) = &l.cmds[0] else { panic!() };
        assert_eq!(cmd.src.w, 24.);
        assert_eq!(cmd.sampling.wrap_x, Wrap::Repeat);
    }
    #[test]
    fn reload_evicts_old_images_but_keeps_the_last_frame() {
        let old = create("import QtQuick\nImage { width: 8; height: 4 }");
        load(&old);
        let decoded = Arc::downgrade(state(&old).data.borrow().as_ref().unwrap());
        let mut frame = DisplayList::default();
        Draw.paint(&old, &mut frame);
        let new = create("import QtQuick\nImage {}");
        load(&new);
        drop(old);
        let Cmd::Image(cmd) = &frame.cmds[0] else { panic!() };
        assert_eq!(cmd.source.read(|p| p.rgba.to_vec()), Some(vec![255; 128]));
        drop(frame);
        assert!(decoded.upgrade().is_none());

        let second = super::load(new.engine(), "image://icon/folder/open", Size::default());
        assert!(Arc::ptr_eq(&pixels(&new).unwrap(), &pixels(&second).unwrap()));
    }

    #[test]
    fn a_replaced_provider_cannot_refill_the_cache() {
        struct Delayed(std::sync::mpsc::Sender<ImageReply>);
        impl ImageProvider for Delayed {
            fn request(&self, _: &str, _: Size, _: f64, done: ImageReply) {
                self.0.send(done).unwrap();
            }
        }

        let o = create("import QtQuick\nImage {}");
        load(&o);
        let old = Arc::downgrade(state(&o).data.borrow().as_ref().unwrap());
        let (send, receive) = std::sync::mpsc::channel();
        add_image_provider(o.engine(), "icon", Arc::new(Delayed(send)));
        assert_eq!(pixels(&o).unwrap().width, 8);
        o.set(SOURCE, Value::Url("image://icon/late".into()));
        assert!(old.upgrade().is_none());

        let reply = receive.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        add_image_provider(o.engine(), "icon", Arc::new(Icon));
        reply(Ok(ImageData::Pixels(Pixels { width: 1, height: 1, rgba: vec![255; 4].into() })));
        settle(&o);
        let late = Arc::downgrade(state(&o).data.borrow().as_ref().unwrap());
        o.set(SOURCE, Value::Url("".into()));
        assert!(late.upgrade().is_none());
    }

    #[test]
    fn pictures_share_only_the_frames_still_in_use() {
        let o = create("import QtQuick\nImage {}");
        load(&o);
        let second = super::load(o.engine(), "image://icon/folder/open", Size::default());
        let frames = o.engine().provided_or(Frames::default);
        assert!(frames.entries.borrow().is_empty());
        let (TextureSource::Picture(a), _) = texture(&o).unwrap() else { panic!() };
        let (TextureSource::Picture(b), _) = texture(&second).unwrap() else { panic!() };
        assert!(Rc::ptr_eq(&a, &b));
        let weak = Rc::downgrade(&a);
        drop((a, b));
        assert!(weak.upgrade().is_none());
        assert_eq!(pixels_at(&second, 1.).unwrap().width, 8);
    }

    #[test]
    fn picture_of_a_drag() {
        struct Ready;
        impl ImageProvider for Ready {
            fn ready(&self, _: &str, _: Size, _: f64) -> Option<Pixels> {
                Some(Pixels { width: 8, height: 4, rgba: vec![255; 128].into() })
            }
            fn request(&self, _: &str, _: Size, _: f64, _: ImageReply) {}
        }
        let o = create("import QtQuick\nItem{}");
        add_image_provider(o.engine(), "icon", Arc::new(Ready));
        let picture = super::load(o.engine(), "image://icon/a", Size::default());
        let size = |scale| pixels_at(&picture, scale).map(|p| (p.width, p.height, p.rgba.len()));
        assert_eq!(size(1.), Some((8, 4, 128)));
        assert_eq!(size(2.), Some((16, 8, 512)));
    }
    #[test]
    fn nine_slice() {
        let o = create("import QtQuick\nBorderImage{width:16;height:12;border{left:1;right:1;top:1;bottom:1}}");
        load(&o);
        let mut l = DisplayList::default();
        Draw.paint(&o, &mut l);
        assert_eq!(l.cmds.len(), 9);
        let Cmd::Image(cmd) = &l.cmds[8] else { panic!() };
        assert_eq!(cmd.dst, Rect::new(1., 1., 14., 10.));
    }

    const SQUARE: &str = "data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 48 48'%3E%3Cpath d='M0 0h48v48h-48z'/%3E%3C/svg%3E";

    #[test]
    fn concurrent_images_share_the_decode_even_if_the_first_goes_away() {
        let o = create("import QtQuick\nItem { Image {} Image {} Image {} Image { cache: false } }");
        let [first, wallpaper, blur, separate] = &item::children(&o)[..] else { panic!() };
        for image in [first, wallpaper, blur, separate] {
            image.set(image::SIZE, Value::IntSize(Size::new(1024., 640.)));
            image.set(SOURCE, Value::Url(SQUARE.into()));
        }
        first.destroy();
        for image in [wallpaper, blur, separate] {
            settle(image);
        }
        let picture = |o: &Obj| state(o).data.borrow().clone().unwrap();
        assert!(Arc::ptr_eq(&picture(wallpaper), &picture(blur)));
        assert!(!Arc::ptr_eq(&picture(wallpaper), &picture(separate)));
    }

    #[test]
    fn an_image_and_an_animation_of_one_file() {
        let colors =
            concat!("file://", env!("CARGO_MANIFEST_DIR"), "/../../tests/conformance/sprites/frames/colors.gif");
        // Whichever comes first, the other doesn't take its picture from the cache.
        for kinds in [["Image", "AnimatedImage"], ["AnimatedImage", "Image"]] {
            decode::forget(colors);
            let [first, second] = kinds;
            let o = create(format!("import QtQuick\nItem {{ {first} {{}} {second} {{}} }}"));
            for (i, kind) in item::children(&o).iter().zip(kinds) {
                let animated = kind == "AnimatedImage";
                if animated {
                    i.set(animated::PLAY, false);
                }
                i.set(SOURCE, Value::Url(colors.into()));
                settle(i);
                i.set(FRAME, 2);
                let drawn = texture(i).unwrap().0.read(|p| p.rgba.to_vec()).unwrap();
                // The frames are red, blue and green. An Image stays at the first, as in Qt.
                let brightest = (0..3).max_by_key(|c| drawn[*c]).unwrap();
                assert_eq!(brightest, usize::from(animated), "{kind}, {first} first");
            }
        }
    }

    #[test]
    fn a_vector_picture_has_the_pixels_of_its_window() {
        let o = create("import QtQuick\nItem { Image { sourceSize: Qt.size(48, 48) } Image {} }");
        let scene = crate::scene::Scene::new(o.engine());
        item::set_parent_item(&o, Some(scene.content()));
        let [vector, bitmap] = &item::children(&o)[..] else { panic!() };
        scene.set_scale(1.75);
        vector.set(SOURCE, Value::Url(SQUARE.into()));
        settle(vector);
        let width = |o: &Obj| texture(o).unwrap().0.size().unwrap().0;
        assert_eq!(width(vector), 84);
        let file = std::env::temp_dir().join(format!("dux-scale-{}.png", std::process::id()));
        decode::save(&Pixels { width: 3, height: 3, rgba: vec![255; 36].into() }, &file).unwrap();
        bitmap.set(SOURCE, Value::Url(format!("file://{}", file.display()).into()));
        settle(bitmap);
        std::fs::remove_file(&file).unwrap();
        scene.set_scale(1.25);
        settle(vector);
        assert_eq!((width(vector), width(bitmap)), (60, 3));
        assert_eq!(vector.num(image::PW), 48.);
    }

    #[test]
    fn a_picture_that_fits_starts_at_the_edge() {
        let o = create("import QtQuick\nImage { width: 42; height: 42; fillMode: Image.PreserveAspectFit }");
        for pixels in 40..120 {
            let d = destination(&o, Size::new(f64::from(pixels) / 1.75, f64::from(pixels) / 1.75));
            assert_eq!((d.x, d.y, d.w), (0., 0., 42.), "{pixels}");
        }
        o.set(image::MODE, 6);
        let d = destination(&o, Size::new(47., 45.));
        assert_eq!((d.x, d.y), (-2., -1.));
    }
}
