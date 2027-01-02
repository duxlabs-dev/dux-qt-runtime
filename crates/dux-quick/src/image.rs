//! Image loading, playback and texture coordinates.
use crate::{
    decode::{self, Decoded, Request},
    grab, host,
    item::{self, ITEM, Visual},
    worker,
};
use dux_engine::builtin::{COMPONENT_ATTACHED, component_attached};
use dux_engine::xhr::{Ticket, Transport};
use dux_engine::{Engine, Native, Obj, Slot, Value, WeakObj, class};
use dux_scene::{
    Affine, Cmd, Color, DisplayList, ImageCmd, Picture, Pixels, Rect, Sampling, Size, TextureSource, Wrap,
};
use item::item as base;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, hash_map::Entry};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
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
            SIZE "sourceSize":Ty::IntSize,flag::RESET|flag::ALWAYS;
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
/// One load, for everybody who asks for the same while it is under way.
struct Reading {
    /// Unless nobody else may find it: the URL can be megabytes of text.
    key: Option<Request>,
    /// In the order they came, as ids only grow.
    waiting: RefCell<BTreeMap<u64, Recipient>>,
    /// Of a transfer, which ends when nobody waits for it any more.
    ticket: Option<Ticket>,
    /// Where it is found while it is under way, unless it isn't for the cache.
    listed: Option<(Weak<Reads>, u64)>,
}
/// By the hash of the URL, as a list can ask for thousands at once.
#[derive(Default)]
struct Reads(RefCell<HashMap<u64, Vec<Weak<Reading>>>>);

impl Drop for Reading {
    fn drop(&mut self) {
        self.unlist();
    }
}
impl Reading {
    /// Whoever asks from here on begins another.
    fn unlist(&self) {
        if let Some((reads, hash)) = &self.listed
            && let Some(reads) = reads.upgrade()
            && let Entry::Occupied(mut same) = reads.0.borrow_mut().entry(*hash)
        {
            same.get_mut().retain(|r| !std::ptr::eq(r.as_ptr(), self));
            if same.get().is_empty() {
                same.remove();
            }
        }
    }
    /// The transfer goes on for the others.
    fn leave(&self, id: u64) {
        let mut waiting = self.waiting.borrow_mut();
        let Some(gone) = waiting.remove(&id) else { return };
        let nobody = waiting.is_empty();
        drop(waiting);
        drop(gone);
        if nobody && let Some(ticket) = &self.ticket {
            self.unlist();
            ticket.cancel();
        }
    }
}

/// Lets an item leave a transfer when it is destroyed, until the picture came.
struct Leaves(WeakObj, u64);
impl Leaves {
    fn new(o: &Obj, read: &Rc<Reading>, id: u64) -> Self {
        let a = o.attached(&COMPONENT_ATTACHED);
        let read = Rc::downgrade(read);
        let handler = a.on(component_attached::DESTRUCTION, move |_, _| {
            if let Some(read) = read.upgrade() {
                read.leave(id);
            }
        });
        Self(a.downgrade(), handler)
    }
}
impl Drop for Leaves {
    fn drop(&mut self) {
        if let Some(a) = self.0.upgrade() {
            a.disconnect(self.1);
        }
    }
}

/// Its part in a transfer that an item waits for.
type Part = (Weak<Reading>, u64);
fn leave((read, id): Part) {
    if let Some(read) = read.upgrade() {
        read.leave(id);
    }
}

class! {
    /// Of a text or an icon, which has no [`State`]. `Component.onDestruction` isn't told to a part of an instance that
    /// is destroyed on its own.
    WAITS "PictureWaits", mod waits {
        state: |_| Rc::new(Waits::default());
    }
}
#[derive(Default)]
struct Waits(RefCell<Vec<Part>>);
impl Native for Waits {
    fn leaving(&self, _: &Obj) {
        self.0.take().into_iter().for_each(leave);
    }
}

/// Has `apply` wait for the picture. Gives a new load and where its result goes, or nothing if a load of the same is
/// under way. As in Qt, only a picture for the cache is shared.
fn join(
    o: &Obj,
    key: &Request,
    cache: bool,
    transfer: bool,
    apply: impl FnOnce(&Obj, ResultImage) + 'static,
) -> Option<(Rc<Reading>, impl FnOnce(ResultImage) + Send + 'static)> {
    let reads = o.engine().provided_or(Reads::default);
    let hash = cache.then(|| {
        let mut hash = DefaultHasher::new();
        key.url.hash(&mut hash);
        hash.finish()
    });
    let known = hash.and_then(|hash| {
        reads.0.borrow().get(&hash)?.iter().filter_map(Weak::upgrade).find(|r| r.key.as_ref() == Some(key))
    });
    let begins = known.is_none();
    let read = known.unwrap_or_else(|| {
        let ticket = transfer.then(|| Ticket::new(None));
        let listed = hash.map(|hash| (Rc::downgrade(&reads), hash));
        let read = Rc::new(Reading { key: cache.then(|| key.clone()), waiting: RefCell::default(), ticket, listed });
        if let Some(hash) = hash {
            reads.0.borrow_mut().entry(hash).or_default().push(Rc::downgrade(&read));
        }
        read
    });
    let id = o.engine().next_id();
    let leaves = transfer.then(|| Leaves::new(o, &read, id));
    if transfer {
        let part = (Rc::downgrade(&read), id);
        if let Some(s) = o.state::<State>() {
            s.network.replace(Some(part));
        } else {
            let waits = o.attached(&WAITS);
            let mut parts = waits.state::<Waits>().unwrap().0.borrow_mut();
            parts.retain(|(read, _)| read.strong_count() != 0);
            parts.push(part);
        }
    }
    let weak = o.downgrade();
    let recipient: Recipient = Box::new(move |result| {
        drop(leaves);
        if let Some(o) = weak.upgrade() {
            apply(&o, result);
        }
    });
    read.waiting.borrow_mut().insert(id, recipient);
    if !begins {
        return None;
    }
    let engine = o.engine().downgrade();
    let all = read.clone();
    let send = worker::reply_to_engine(o.engine(), move |result: ResultImage| {
        let waiting = all.waiting.take();
        // Whoever asks from here on, such as a handler that tries again, begins another.
        drop(all);
        for receive in waiting.into_values() {
            receive(result.clone());
        }
        // A slow read may finish after the window has already settled.
        if let Ok(img) = result
            && img.is_large()
            && Arc::strong_count(&img) == 2
            && let Some(host) = engine.upgrade().and_then(|e| e.provided::<host::Host>())
        {
            host.large_let_go();
        }
    });
    Some((read, send))
}

fn fetch(o: &Obj, r: Request, cache: bool, apply: impl FnOnce(&Obj, ResultImage) + 'static) {
    if r.url.starts_with(grab::SCHEME) {
        return fetch_grab(o, &r, apply);
    }
    let generation = state(o).generation.get();
    let loading = |o: &Obj| {
        o.set_together(&[(PROGRESS, 0.into()), (STATUS, 2.into())]);
        !o.is_ending() && generation == state(o).generation.get()
    };
    request(o, r, cache, !o.flag(ASYNC), loading, apply)
}

/// Gives the picture to `apply`: at once if it's there, else after `loading`, which says whether it is still wanted
/// once the handlers of the program ran. `now` takes one that a provider has ready.
pub(crate) fn request(
    o: &Obj,
    mut r: Request,
    cache: bool,
    now: bool,
    loading: impl FnOnce(&Obj) -> bool,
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
    if !loading(o) {
        return;
    }
    let transport = provider.as_ref().and_then(|(p, _)| p.clone().transport());
    let Some((read, send)) = join(o, &r, cache, transport.is_some(), apply) else { return };
    let key = cache.then(|| r.clone());
    let done = move |result: Result<Decoded, String>| {
        let result = result.map(Arc::new);
        if let (Some(key), Ok(img)) = (key, &result) {
            decode::remember(key, img.clone())
        }
        send(result);
    };
    if let (Some(t), Some(network)) = (&read.ticket, transport) {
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
    request(o, r, true, true, |_| true, taken)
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

/// The `sourceSize` of an image. A part of -1 is that of the picture.
#[derive(Clone, Copy)]
struct Sizes {
    asked: Size,
    /// What it was after the last picture, which the next one is compared with.
    told: Size,
    /// Whether it changed with the picture, and that is still to be told.
    is_new: bool,
}

impl Default for Sizes {
    fn default() -> Self {
        let none = Size::new(-1., -1.);
        Self { asked: none, told: none, is_new: false }
    }
}

#[derive(Default)]
struct State {
    network: RefCell<Option<Part>>,
    measuring: Cell<bool>,
    external: Cell<bool>,
    generation: Cell<u64>,
    sizes: Cell<Sizes>,
    /// Whether it takes pictures pixel for pixel, whatever the screen's scale.
    unscaled: Cell<bool>,
    /// The scale of the window that it was loaded for.
    scale: Cell<f64>,
    /// The URL is a picture's text of megabytes, and every step to its pixels has had a copy.
    long: Cell<bool>,
    data: RefCell<Option<Arc<Decoded>>>,
    /// Keeps the texture while the item is hidden, once that is all there is of the picture.
    held: RefCell<Option<Rc<Shown>>>,
    external_pixels: RefCell<Option<Rc<Pixels>>>,
    timer: Cell<u64>,
    loops: Cell<i32>,
}

/// The text of a URL from here on is worth freeing soon.
const LONG: usize = 1 << 20;

fn let_go(o: &Obj, old: Option<Arc<Decoded>>) {
    if old.is_some_and(|old| old.is_large()) {
        large_gone(o)
    }
}

/// Has what was freed go back to the system once things are quiet.
fn large_gone(o: &Obj) {
    if let Some(host) = o.engine().provided::<crate::host::Host>() {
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
    fn leave_transfer(&self) {
        self.network.take().into_iter().for_each(leave);
    }
    fn fetch(&self, o: &Obj, retain: bool) {
        if self.external.get() {
            return;
        }
        self.leave_transfer();
        let generation = o.engine().next_id();
        self.generation.set(generation);
        self.cancel(o);
        let source = o.string(SOURCE);
        if self.long.replace(source.len() >= LONG) {
            large_gone(o)
        }
        if source.is_empty() {
            self.clear(o);
            if generation == self.generation.get() {
                o.set_together(&[(PROGRESS, 0.into()), (STATUS, 0.into())]);
            }
            if generation == self.generation.get() {
                self.tell_size(o);
            }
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
            size: self.size_to_load(o),
            scale: if self.unscaled.get() { 1. } else { self.scale.get() },
            clip: Rect::default(),
            auto: false,
            preserve_aspect: keeps_shape(o),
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
                    s.note_size(o);
                    s.measure(o);
                    item::update(o);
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
                        if generation != s.generation.get() {
                            return;
                        }
                        s.tell_size(o);
                    }
                    if generation == s.generation.get() {
                        o.set(COUNT, count as i32);
                        s.tick(o)
                    }
                }
                Err(e) => {
                    o.warn(&complaint(o, &resolve(o, &o.string(SOURCE)), &e));
                    s.clear(o);
                    if generation == s.generation.get() {
                        o.set_together(&[(PROGRESS, 1.into()), (STATUS, 3.into())]);
                    }
                    if generation == s.generation.get() {
                        s.tell_size(o);
                    }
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
        self.note_size(o);
        self.measure(o);
    }
    /// The pixels of the frame that is shown.
    fn picture_size(&self, o: &Obj) -> Size {
        if self.external.get() {
            return self.natural();
        }
        let data = self.data.borrow();
        let shown = data.as_ref().and_then(|d| d.frames.get(d.shown(o.num(FRAME) as usize)));
        shown.map_or_else(Size::default, |p| Size::new(p.width.into(), p.height.into()))
    }
    /// As in Qt a picture comes in its own size unless both parts are given, or the one that is decides as its shape is
    /// kept.
    fn size_to_load(&self, o: &Obj) -> Size {
        let Size { w, h } = self.sizes.get().asked;
        let is_own = (w < 0. || h < 0.) && !o.is_class(&ANIMATED) && !keeps_shape(o);
        if is_own { Size::default() } else { Size::new(w.max(0.), h.max(0.)) }
    }
    /// What `sourceSize` is with these parts asked for.
    fn source_size(&self, o: &Obj, asked: Size) -> Size {
        if asked.w != -1. && asked.h != -1. {
            return asked;
        }
        let own = self.picture_size(o);
        let part = |asked, own| if asked == -1. { own } else { asked };
        Size::new(part(asked.w, own.w), part(asked.h, own.h))
    }
    /// The picture is another one, or there is none any more. As in Qt the size is there at once, and told last.
    fn note_size(&self, o: &Obj) {
        if o.is_class(&BORDER) {
            o.set(border::SIZE, Value::IntSize(self.picture_size(o)));
            return;
        }
        let sizes = self.sizes.get();
        let value = Value::IntSize(self.source_size(o, sizes.asked));
        if !o.get(image::SIZE).same(&value) {
            o.set_quiet(image::SIZE, value);
            self.sizes.set(Sizes { is_new: true, ..sizes });
        }
    }
    fn tell_size(&self, o: &Obj) {
        if o.is_class(&BORDER) {
            return;
        }
        let Sizes { asked, told, is_new } = self.sizes.get();
        let size = self.source_size(o, asked);
        if is_new || size != told {
            self.sizes.set(Sizes { asked, told: size, is_new: false });
            o.announce(image::SIZE)
        }
    }
    fn select(&self, o: &Obj) {
        let Some(data) = self.data.borrow().clone() else { return };
        if data.frames.get(data.shown(o.num(FRAME) as usize)).is_none() {
            return;
        }
        self.note_size(o);
        self.measure(o);
        item::update(o);
        self.tell_size(o);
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
            o.set(s, Value::IntSize(Sizes::default().asked));
        }
        own
    }
    fn complete(&self, o: &Obj) {
        if o.is_class(&IMAGE) {
            self.paint_size(o, false);
        }
        if !o.string(SOURCE).is_empty() {
            self.load(o)
        }
    }
    fn leaving(&self, o: &Obj) {
        self.leave_transfer();
        if self.long.take() || self.data.borrow().as_ref().is_some_and(|d| d.is_large()) {
            large_gone(o)
        }
        self.cancel(o)
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == image::SIZE
            && o.is_class(&IMAGE)
            && let Value::IntSize(asked) = v
        {
            let sizes = self.sizes.get();
            if sizes.asked == asked {
                return None;
            }
            self.sizes.set(Sizes { asked, ..sizes });
            return Some(Value::IntSize(self.source_size(o, asked)));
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
fn keeps_shape(o: &Obj) -> bool {
    o.is_class(&IMAGE) && matches!(o.num(image::MODE) as i32, 1 | 2)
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
    s.note_size(o);
    s.measure(o);
    item::update(o);
    s.tell_size(o)
}
/// The size to make its frames in, 0 where that is left open.
pub fn size_of_frames(o: &Obj) -> Size {
    state(o).size_to_load(o)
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

    /// Hands every transfer to the test, which answers it, and tells it of each that is given up.
    struct Server(std::sync::mpsc::Sender<Event>);
    enum Event {
        Asks(String, Answer),
        GivenUp(String),
    }
    type Answer = std::sync::mpsc::Sender<Result<(u16, Vec<u8>), String>>;
    impl Transport for Server {
        fn request(&self, _: dux_engine::xhr::Request) -> Result<dux_engine::xhr::Response, String> {
            unreachable!()
        }
        fn host(&self, r: &dux_engine::xhr::Request) -> String {
            r.url.split('/').nth(2).unwrap().into()
        }
        fn transfer(
            &self,
            r: dux_engine::xhr::Request,
            transfer: &dux_engine::xhr::Transfer,
        ) -> Result<dux_engine::xhr::Response, String> {
            let (answer, answered) = std::sync::mpsc::channel();
            let (stop, tell, url) = (answer.clone(), self.0.clone(), r.url.clone());
            transfer.interrupt_with(move || {
                _ = tell.send(Event::GivenUp(url));
                _ = stop.send(Err("given up".into()));
            })?;
            self.0.send(Event::Asks(r.url, answer)).map_err(|e| e.to_string())?;
            let answer = answered.recv().unwrap();
            transfer.detach();
            let (status, body) = answer?;
            Ok(dux_engine::xhr::Response { status, body, ..Default::default() })
        }
    }
    impl ImageProvider for Server {
        fn transport(self: Arc<Self>) -> Option<Arc<dyn Transport>> {
            Some(self)
        }
        fn request(&self, _: &str, _: Size, _: f64, _: ImageReply) {
            unreachable!()
        }
    }
    struct Asked(std::sync::mpsc::Receiver<Event>);
    impl Asked {
        fn serve(o: &Obj) -> Self {
            let (tx, rx) = std::sync::mpsc::channel();
            set_network_provider(o.engine(), Arc::new(Server(tx)));
            Self(rx)
        }
        fn next(&self) -> Event {
            self.0.recv_timeout(std::time::Duration::from_secs(10)).expect("nothing happens")
        }
        fn transfer(&self, url: &str) -> Answer {
            match self.next() {
                Event::Asks(at, answer) if at == url => answer,
                Event::Asks(at, _) => panic!("asks for {at}"),
                Event::GivenUp(at) => panic!("gives up {at}"),
            }
        }
        fn given_up(&self, url: &str) {
            assert!(matches!(self.next(), Event::GivenUp(at) if at == url));
        }
    }
    fn picture() -> Result<(u16, Vec<u8>), String> {
        let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='7' height='9'><rect width='7' height='9'/></svg>";
        Ok((200, svg.into()))
    }
    fn settle_as(o: &Obj, status: f64) {
        for _ in 0..10_000 {
            o.engine().poll();
            if o.num(STATUS) == status {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("the status is {}", o.num(STATUS))
    }
    fn show(o: &Obj, url: &str) {
        o.set(SOURCE, Value::Url(url.into()))
    }

    #[test]
    fn equal_pictures_from_the_network_are_one_transfer_and_one_decode() {
        let o = create(
            "import QtQuick\nItem { Image {} Image {} BorderImage {} Image { cache: false } \
             Image { sourceSize: Qt.size(14, 18) } AnimatedImage {} }",
        );
        let asked = Asked::serve(&o);
        let url = "http://once.test/a.svg";
        let all = item::children(&o);
        all.iter().for_each(|i| show(i, url));
        // One for the first three, one that isn't for the cache, one of another size, and one with every frame.
        for _ in 0..4 {
            asked.transfer(url).send(picture()).unwrap();
        }
        all.iter().for_each(|i| settle_as(i, 1.));
        let shown: Vec<_> = all.iter().map(|i| pixels(i).unwrap()).collect();
        assert!(Arc::ptr_eq(&shown[0], &shown[1]) && Arc::ptr_eq(&shown[0], &shown[2]));
        assert!(!Arc::ptr_eq(&shown[0], &shown[3]) && !Arc::ptr_eq(&shown[0], &shown[5]));
        assert_eq!((shown[0].width, shown[4].width), (7, 14));
    }

    #[test]
    fn a_transfer_ends_with_the_last_that_waits_for_it() {
        let o = create("import QtQuick\nItem { Image {} Image {} }");
        let asked = Asked::serve(&o);
        let [first, second] = &item::children(&o)[..] else { panic!() };
        let [a, b] = ["http://last.test/a.svg", "http://last.test/b.svg"];
        [first, second].iter().for_each(|i| show(i, a));
        let answer = asked.transfer(a);
        first.destroy();
        answer.send(picture()).unwrap();
        settle_as(second, 1.);

        show(second, b);
        let _given_up = asked.transfer(b);
        show(second, "");
        asked.given_up(b);
        // It is wanted again before the end of the old one was noticed.
        show(second, b);
        asked.transfer(b).send(picture()).unwrap();
        settle_as(second, 1.);
    }

    #[test]
    fn a_failed_transfer_fails_for_all_and_is_tried_again() {
        let o = create("import QtQuick\nItem { Image {} Image {} }");
        let asked = Asked::serve(&o);
        let all = item::children(&o);
        o.engine().on_warning(|_| {});
        let url = "http://fails.test/a.svg";
        for (answer, status) in [(Ok((404, Vec::new())), 3.), (Err("dropped".into()), 3.), (picture(), 1.)] {
            all.iter().for_each(|i| show(i, url));
            asked.transfer(url).send(answer).unwrap();
            all.iter().for_each(|i| settle_as(i, status));
            all.iter().for_each(|i| show(i, ""));
        }
    }

    #[test]
    fn a_handler_that_tries_again_gets_another_transfer() {
        let o = create(
            "import QtQuick\nItem { Image { onStatusChanged: if (status === Image.Error) { source = ''; \
             source = 'http://again.test/a.svg' } } Image {} }",
        );
        o.engine().on_warning(|_| {});
        let asked = Asked::serve(&o);
        let [again, other] = &item::children(&o)[..] else { panic!() };
        let url = "http://again.test/a.svg";
        [again, other].iter().for_each(|i| show(i, url));
        asked.transfer(url).send(Err("dropped".into())).unwrap();
        settle_as(other, 3.);
        asked.transfer(url).send(picture()).unwrap();
        settle_as(again, 1.);
    }

    #[test]
    fn a_handler_of_loading_that_wants_another_picture_gets_only_that() {
        let o = create(
            "import QtQuick\nItem {
                component Restless: Image {
                    property var then: []
                    property bool busy
                    onStatusChanged: if (status === Image.Loading && !busy) {
                        busy = true
                        for (const next of then) source = next
                        busy = false
                    }
                }
                Image {}
                Restless { then: [''] }
                Restless { then: ['', 'http://during.test/a.svg'] }
                Restless { then: ['http://during.test/b.svg'] }
            }",
        );
        let asked = Asked::serve(&o);
        let [plain, clears, repeats, switches] = &item::children(&o)[..] else { panic!() };
        let [a, b] = ["http://during.test/a.svg", "http://during.test/b.svg"];
        show(plain, a);
        let _given_up = asked.transfer(a);
        show(clears, a);
        show(plain, "");
        asked.given_up(a);

        for (image, url) in [(repeats, a), (switches, b)] {
            show(image, a);
            let _given_up = asked.transfer(url);
            show(image, "");
            asked.given_up(url);
        }
    }

    #[test]
    fn owners_that_are_no_image_leave_a_transfer_when_they_go() {
        let o = create("import QtQuick\nItem { component Row: Item {} Row {} Item {} }");
        let asked = Asked::serve(&o);
        let [row, part] = &item::children(&o)[..] else { panic!() };
        let url = "http://owners.test/a.svg";
        // A view lets go of a row long before it destroys it.
        for (owner, go) in [(row, Obj::retire as fn(&Obj)), (part, Obj::destroy)] {
            super::picture(owner, url, Size::default(), |_, _| panic!("nobody is left"));
            let _given_up = asked.transfer(url);
            go(owner);
            asked.given_up(url);
        }
    }

    struct Slow(std::sync::mpsc::Sender<ImageReply>);
    impl ImageProvider for Slow {
        fn request(&self, _: &str, _: Size, _: f64, done: ImageReply) {
            self.0.send(done).unwrap();
        }
    }
    fn square(side: u32) -> Result<ImageData, String> {
        Ok(ImageData::Pixels(Pixels { width: side, height: side, rgba: vec![255; (side * side * 4) as usize].into() }))
    }

    #[test]
    fn equal_pictures_of_a_provider_are_one_request() {
        let o = create("import QtQuick\nItem { Image {} Image { asynchronous: true } }");
        let (tx, rx) = std::sync::mpsc::channel();
        add_image_provider(o.engine(), "slow", Arc::new(Slow(tx)));
        let all = item::children(&o);
        all.iter().for_each(|i| show(i, "image://slow/a"));
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap()(square(1));
        all.iter().for_each(|i| settle_as(i, 1.));
    }

    #[test]
    fn a_replaced_provider_answers_only_those_that_asked_it() {
        let o = create("import QtQuick\nItem { Image {} Image {} }");
        let all = item::children(&o);
        let ask = |i: usize| {
            let (tx, rx) = std::sync::mpsc::channel();
            add_image_provider(o.engine(), "slow", Arc::new(Slow(tx)));
            show(&all[i], "image://slow/a");
            rx.recv_timeout(std::time::Duration::from_secs(10)).expect("no request")
        };
        let [old, new] = [0, 1].map(ask);
        new(square(2));
        old(square(1));
        all.iter().for_each(|i| settle_as(i, 1.));
        assert_eq!([0, 1].map(|i| pixels(&all[i]).unwrap().width), [1, 2]);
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
