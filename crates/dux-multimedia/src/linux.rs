//! Playback with GStreamer. Only the worker which built a pipeline uses it.
//! GStreamer owns its decoder threads. QML never receives borrowed buffers.
//!
//! A picture comes in the decoder's own memory on the GPU, or as its planes, which the GPU makes colours of, or as RGBA
//! that GStreamer converted, each where the one before can't be.
use std::any::Any;
use std::cell::Cell;
use std::ffi::{CStr, CString};
use std::os::fd::OwnedFd;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use dux_scene::{
    Dmabuf, DmabufPlane, Hdr, HdrCurve, Pixels, Planar, PlanarFormat, PlanarPlane, Primaries, VideoMemory,
    VideoSurface, YuvMatrix,
};

use super::{
    audio::Clip,
    output::Device,
    session::{Info, Look, Tick},
};
use rustix::event::{PollFd, PollFlags, poll};
use rustix::io::Errno;

use gst::{
    Api, Buffer, Bus, Colours, Crop, Element, Hear, Laps, List, Monitor, Owned, Property, Provider, Sample, Structure,
    VideoApi, Watch, api, memory_api,
};

#[path = "linux/gst.rs"]
mod gst;
#[path = "linux/plugins.rs"]
mod plugins;

pub use plugins::helped;

/// Goes through once what makes the first video slow, which loads the decoders and the driver of the card. GStreamer opens
/// each card for that. Where it would wake one, only what is no decoder's is gone through, until there is a video.
/// What comes with the `Takes` is let go of once that is over.
pub fn warm_up<T: Send + 'static>(with: impl FnOnce() -> (Takes, T)) {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::Relaxed) {
        let (takes, held) = with();
        dux_quick::worker::submit(move || {
            let _held = held;
            memory_api();
            let (url, takes) = if wakes_one(Path::new("/sys/class/drm")) {
                (silence(), Takes::default())
            } else {
                (darkness(), takes)
            };
            drop(Stream::open_with(&url, None, takes, false))
        })
    }
}

/// Whether a card sleeps that opening it wakes. The kernel's amdgpu, radeon and nouveau resume it in their open call
/// (`pm_runtime_get_sync`, Linux 6.17). NVIDIA's own driver, `nvidia`, doesn't, and one stayed asleep in a test. Any other
/// counts as if it did.
fn wakes_one(cards: &Path) -> bool {
    let wakes = |card: PathBuf| {
        let state = std::fs::read_to_string(card.join("device/power/runtime_status")).unwrap_or_default();
        let is_up = matches!(state.trim(), "active" | "resuming" | "unsupported");
        !is_up && !std::fs::read_link(card.join("device/driver")).is_ok_and(|d| d.ends_with("nvidia"))
    };
    let nodes = std::fs::read_dir(cards).into_iter().flatten().flatten();
    nodes.filter(|n| n.file_name().to_string_lossy().starts_with("renderD")).any(|n| wakes(n.path()))
}

/// Two black pictures of 256 by 256 in VP9.
fn darkness() -> String {
    format!("data:video/webm;base64,{}", include_str!("linux/black.webm.txt").replace('\n', ""))
}

/// A WAV of 80 samples, all 0.
fn silence() -> String {
    format!("data:audio/x-wav;base64,UklGRsQAAABXQVZFZm10IBAAAAABAAEAQB8AAIA+AAACABAAZGF0Ya{}", "A".repeat(218))
}

/// GStreamer's first start for a user takes a while, so it begins before it is needed.
pub fn get_ready() {
    if plugins::is_missing() {
        dux_quick::worker::submit(|| _ = api())
    }
}

pub enum Picture {
    Pixels(Pixels),
    /// In the decoder's own memory, for a `VideoSurface`.
    Memory(Dmabuf),
    Filled(Filled),
}

/// Its planes where the GPU reads them, for the `VideoSurface` that `by` is of.
pub struct Filled {
    pub size: (u32, u32),
    pub picture: Box<dyn Any + Send>,
    pub by: Arc<dyn VideoMemory>,
}

/// What a surface didn't draw.
pub struct Refused {
    kind: Kind,
    by: Option<Arc<dyn VideoMemory>>,
}

/// The later ones ask less of the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Memory,
    Planes,
    Pixels,
}

impl Picture {
    fn kind(&self) -> Kind {
        match self {
            Self::Memory(_) => Kind::Memory,
            Self::Filled(_) => Kind::Planes,
            Self::Pixels(_) => Kind::Pixels,
        }
    }

    pub fn refused(&self) -> Refused {
        let by = if let Self::Filled(p) = self { Some(p.by.clone()) } else { None };
        Refused { kind: self.kind(), by }
    }
}

fn same(a: Option<&Arc<dyn VideoMemory>>, b: Option<&Arc<dyn VideoMemory>>) -> bool {
    a.map(|a| Arc::as_ptr(a).cast::<()>()) == b.map(|b| Arc::as_ptr(b).cast())
}

/// What pictures may come in besides pixels.
#[derive(Default)]
pub struct Takes {
    /// Formats with a layout of the GPU's memory, as GStreamer writes them.
    layouts: Vec<String>,
    planes: Option<Arc<dyn VideoMemory>>,
}

impl Takes {
    pub fn of(surface: &dyn VideoSurface) -> Self {
        // A decoder takes the one that has the bits of its video.
        let of = |ten_bits, all: Vec<u64>| all.into_iter().map(move |l| format_name(ten_bits, l));
        let layouts = of(false, surface.layouts()).chain(of(true, surface.ten_bit_layouts())).collect();
        Self { layouts, planes: surface.memory() }
    }

    /// The first kind from `kind` on that there is.
    fn from(&self, kind: Kind) -> Kind {
        match kind {
            Kind::Memory if !self.layouts.is_empty() => kind,
            Kind::Memory | Kind::Planes if self.planes.is_some() => Kind::Planes,
            _ => Kind::Pixels,
        }
    }

    /// What the sink accepts of this kind and of those after it. A decoder that has none of them gets a converter.
    fn caps(&self, kind: Kind) -> String {
        let mut caps = String::new();
        if kind == Kind::Memory {
            let of = |l: &String| format!("video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format={l};");
            caps.extend(self.layouts.iter().map(of));
        }
        if kind <= Kind::Planes && self.planes.is_some() {
            caps += &format!("video/x-raw,format={{{}}};", PLANAR.map(|(name, _)| name).join(","));
        }
        caps + PLAIN
    }
}

const PLANAR: [(&str, PlanarFormat); 4] = [
    ("NV12", PlanarFormat::Nv12),
    ("I420", PlanarFormat::I420),
    ("P010_10LE", PlanarFormat::P010),
    ("I420_10LE", PlanarFormat::I010),
];

const PLAIN: &str = "video/x-raw,format=RGBA";

/// As GStreamer writes it: memory in rows, whose modifier is 0, is without one.
fn format_name(ten_bits: bool, layout: u64) -> String {
    let format = if ten_bits { "P010" } else { "NV12" };
    if layout == 0 { format.into() } else { format!("{format}:{layout:#018x}") }
}

/// Whether it has ten bits, and the modifier.
fn layout_of(name: &str) -> Option<(bool, u64)> {
    let (format, layout) = name.split_once(':').unwrap_or((name, "0x0"));
    let ten_bits = match format {
        "NV12" => false,
        "P010" => true,
        _ => return None,
    };
    Some((ten_bits, u64::from_str_radix(layout.strip_prefix("0x")?, 16).ok()?))
}

/// Takes a picture on whatever thread it comes.
type Hand = Box<dyn Fn(Picture, Look) + Send + Sync>;

/// Where pictures go while it plays, on the thread that brings them. One more thread between would be one more that waits
/// for a core on a busy machine, with room for a single picture in the sink.
#[derive(Default)]
struct Way {
    to: OnceLock<Hand>,
    planes: Mutex<Option<Arc<dyn VideoMemory>>>,
    turned: OnceLock<Look>,
    /// The last one that nobody took yet, where there is no `to`.
    kept: Mutex<Option<(Picture, Look)>>,
    /// Why one couldn't be read.
    failed: Mutex<Option<&'static str>>,
}

impl Way {
    fn read(&self, sample: Owned<Sample>) -> Result<(Picture, Look), &'static str> {
        let a = api().map_err(|_| "no GStreamer")?;
        let mut look = self.turned.get().copied().unwrap_or_default();
        if let Some(pixel) = pixel(a, &sample) {
            look.pixel = pixel
        }
        let planes = held(&self.planes).clone();
        // It is called from C, which must not see a panic.
        let read = catch_unwind(AssertUnwindSafe(|| picture(a, sample, planes.as_ref())));
        Ok((read.unwrap_or(Err("reading it crashed"))?, look))
    }
}

impl Watch for Way {
    fn came(&self, sink: &Element) {
        let Some(sample) = api().ok().and_then(|a| (a.gst_app_sink_try_pull_sample)(sink, 0)) else { return };
        match (self.read(sample), self.to.get()) {
            (Ok((picture, look)), Some(to)) => to(picture, look),
            (Ok(shown), None) => _ = held(&self.kept).replace(shown),
            (Err(why), _) => _ = held(&self.failed).replace(why),
        }
    }
}

fn held<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Stream {
    api: &'static Api,
    root: Owned<Element>,
    bus: Owned<Bus>,
    gain: Option<Owned<Element>>,
    sink: Option<Owned<Element>>,
    audio: Option<Owned<Element>>,
    paused: Cell<bool>,
    takes: Takes,
    /// Pictures come as this kind or a later one.
    kind: Kind,
    /// What a pipeline forgets when it starts anew.
    tracks: Cell<[Option<i32>; 3]>,
    rate: f64,
    /// How often to start again at the end, -1 for ever.
    more: i32,
    /// It plays up to a point from where it can go on without a stop, instead of to the end.
    goes_on: bool,
    /// There is no decoder or the like for a part of it.
    lacks: Cell<bool>,
    /// All of it was read, though not yet shown.
    is_read: Cell<bool>,
    /// The times that it was started again and that weren't seen yet.
    ahead: u32,
    laps: Arc<Laps>,
    last: i64,
    /// Where it goes on once it is awake again. `None` while it is.
    asleep: Option<i64>,
    way: Arc<Way>,
    pub info: Info,
}
const SLOW: &str = "Could not preroll media";
const TIME: i32 = 3;
const NULL: i32 = 1;
const PAUSED: i32 = 3;
const PLAYING: i32 = 4;
const MS: i64 = 1_000_000;
/// For a picture that a decoder has handed out. One that takes longer hangs.
const SLOWEST: Duration = Duration::from_secs(1);
const EOS_OR_ERROR: u32 = 3;
const ELEMENT: u32 = 1 << 15;
const SEGMENT_DONE: u32 = 1 << 17;
const FLUSH: u32 = 1;
const ACCURATE: u32 = 2;
const SEGMENT: u32 = 8;
const SEEK_NONE: i32 = 0;
const SEEK_SET: i32 = 1;

fn element(a: &Api, name: &CStr) -> Result<Owned<Element>, String> {
    let made = (a.gst_element_factory_make)(name.into(), None)
        .ok_or_else(|| format!("Missing GStreamer element {}", name.to_string_lossy()))?;
    // A new one is floating: playbin would take the only reference.
    (a.gst_object_ref_sink)(&made);
    Ok(made)
}

fn found<T>(it: Option<T>) -> Result<T, String> {
    it.ok_or_else(|| "GStreamer element unavailable".into())
}

impl Stream {
    fn of(api: &'static Api, root: Owned<Element>) -> Result<Self, String> {
        let bus = found((api.gst_element_get_bus)(&root))?;
        Ok(Self {
            api,
            root,
            bus,
            gain: None,
            sink: None,
            audio: None,
            paused: Cell::new(true),
            takes: Takes::default(),
            kind: Kind::Pixels,
            tracks: Cell::default(),
            rate: 1.,
            more: 0,
            goes_on: false,
            is_read: Cell::default(),
            lacks: Cell::default(),
            ahead: 0,
            laps: Arc::default(),
            last: 0,
            asleep: None,
            way: Arc::default(),
            info: Info::default(),
        })
    }

    pub fn open(url: &str, target: Option<&str>, takes: Takes) -> Result<Self, String> {
        Self::open_with(url, target, takes, true)
    }

    /// Where it `needs_all`, plugins that aren't in the list are looked for if one is missing.
    fn open_with(url: &str, target: Option<&str>, takes: Takes, needs_all: bool) -> Result<Self, String> {
        let a = api()?;
        plugins::drawn_with(a, takes.layouts.iter().filter_map(|l| Some(layout_of(l)?.1)));
        let url = CString::new(url).map_err(|_| "Invalid URL")?;
        let root = element(a, c"playbin")?;
        let video = element(a, c"appsink")?;
        let audio = element(a, if target.is_some() { c"pipewiresink" } else { c"fakesink" })?;
        let kind = if memory_api().is_some() { takes.from(Kind::Memory) } else { Kind::Pixels };
        accept(a, &video, &takes.caps(kind))?;
        if kind < Kind::Pixels {
            video.understands_padding(a);
        }
        // A decoder has few buffers, and pixels take much memory: only what waits is kept.
        video.set(a, c"enable-last-sample", Property::Bool(false));
        video.set(a, c"max-buffers", Property::Uint(1));
        video.set(a, c"drop", Property::Bool(true));
        video.set(a, c"sync", Property::Bool(true));
        root.prepares_parts(a);
        // All that it has by itself but colours to adjust, whose parts take longer to make than the rest together.
        (a.gst_util_set_object_arg)(&root, c"flags".into(), c"video+audio+text+soft-volume+deinterlace".into());
        let laps = Arc::default();
        for sink in [&video, &audio] {
            sink.keeps_time(a, &laps)
        }
        root.set(a, c"uri", Property::Text(Some(&url)));
        root.set(a, c"video-sink", Property::Element(&video));
        root.set(a, c"audio-sink", Property::Element(&audio));
        if target.is_none() {
            audio.set(a, c"sync", Property::Bool(true));
        }
        let mut s = Self::of(a, root)?;
        s.sink = Some(video);
        s.audio = target.map(|_| audio);
        s.takes = takes;
        s.kind = kind;
        s.laps = laps;
        if let Some(sink) = &s.sink {
            sink.tells(a, &s.way)
        }
        held(&s.way.planes).clone_from(&s.takes.planes);
        s.device(target.unwrap_or_default());
        let mut opened = s.preroll();
        if needs_all && s.lacks.get() && plugins::load_rest(a) {
            opened = s.restart(kind).map(drop);
        }
        // A decoder can promise a kind that it then doesn't give. A picture that is slow to come stays so.
        while opened.as_ref().is_err_and(|e| e != SLOW) && s.kind < Kind::Pixels && s.root.int(a, c"n-video") > 0 {
            let next = if s.kind == Kind::Memory { Kind::Planes } else { Kind::Pixels };
            opened = s.restart(s.takes.from(next)).map(drop);
        }
        opened?;
        _ = s.way.turned.set(s.sink.as_ref().and_then(|v| v.orientation(a)).map_or_else(Look::default, |t| turned(&t)));
        let mut duration = 0;
        (a.gst_element_query_duration)(&s.root, TIME, &mut duration);
        s.info = Info {
            duration: (duration / MS).max(0),
            audio: s.root.int(a, c"n-audio"),
            video: s.root.int(a, c"n-video"),
            text: s.root.int(a, c"n-text"),
            ..Default::default()
        };
        Ok(s)
    }

    /// Has the pictures go to `to` while it plays, and no longer come with a tick.
    pub fn hand_to(&self, to: impl Fn(Picture, Look) + Send + Sync + 'static) {
        _ = self.way.to.set(Box::new(to));
    }

    /// Until the first picture is there.
    fn preroll(&self) -> Result<(), String> {
        self.play(false)?;
        let mut state = 0;
        let result = (self.api.gst_element_get_state)(&self.root, Some(&mut state), None, 5_000_000_000);
        self.ended()?;
        if result == 0 || state < PAUSED {
            return Err(SLOW.into());
        }
        Ok(())
    }

    pub fn clip(clip: &Clip, target: &str) -> Result<Self, String> {
        let a = api()?;
        // Only integers from the decoded format enter the pipeline description.
        let desc = CString::new(format!(
            "appsrc name=pcm ! rawaudioparse pcm-format=s16le sample-rate={} num-channels={} ! audioconvert ! \
             audioresample ! volume name=gain ! pipewiresink name=out",
            clip.rate, clip.channels
        ))
        .map_err(|e| e.to_string())?;
        let mut error = None;
        let root = (a.gst_parse_launch)(desc.as_c_str().into(), &mut error);
        if let Some(error) = error {
            return Err(error.message());
        }
        let root = found(root)?;
        let part = |name: &CStr| found((a.gst_bin_get_by_name)(&root, name.into()));
        let (src, gain, audio) = (part(c"pcm")?, part(c"gain")?, part(c"out")?);
        let bytes = size_of_val(clip.samples.as_slice());
        let buffer = (a.gst_buffer_new_allocate)(None, bytes, None).ok_or("No audio buffer")?;
        buffer.fill(a, &clip.samples);
        (a.gst_app_src_push_buffer)(&src, buffer);
        (a.gst_app_src_end_of_stream)(&src);
        let mut s = Self::of(a, root)?;
        s.gain = Some(gain);
        s.audio = Some(audio);
        s.info = Info { duration: clip.duration(), audio: 1, ..Default::default() };
        s.device(target);
        Ok(s)
    }

    pub fn play(&self, on: bool) -> Result<(), String> {
        if (self.api.gst_element_set_state)(&self.root, if on { PLAYING } else { PAUSED }) == 0 {
            self.ended()?;
            return Err("GStreamer state change failed".into());
        }
        self.paused.set(!on);
        Ok(())
    }

    pub fn device(&self, name: &str) {
        if let Some(audio) = &self.audio
            && let Ok(name) = CString::new(name)
        {
            audio.set(self.api, c"target-object", Property::Text((!name.is_empty()).then_some(&name)));
        }
    }

    /// Has the pictures come as a surface takes them, which refused one and now takes `takes`. Says where it stands.
    pub fn plain(&mut self, refused: Refused, takes: Takes) -> Result<i64, String> {
        if refused.kind < self.kind || self.kind == Kind::Pixels {
            return Ok(self.position());
        }
        let known = same(self.takes.planes.as_ref(), takes.planes.as_ref());
        self.takes = takes;
        held(&self.way.planes).clone_from(&self.takes.planes);
        match refused.kind {
            Kind::Memory => self.restart(self.takes.from(Kind::Planes)),
            _ if same(refused.by.as_ref(), self.takes.planes.as_ref()) => self.restart(Kind::Pixels),
            // One more that was on its way to a GPU which is gone.
            _ if known => Ok(self.position()),
            _ => self.restart(self.takes.from(Kind::Planes)),
        }
    }

    /// Not every decoder can change to another kind of memory on the way, so the pipeline starts anew.
    fn restart(&mut self, kind: Kind) -> Result<i64, String> {
        let at = self.position();
        let Some(sink) = &self.sink else { return Ok(at) };
        let playing = !self.paused.get();
        (self.api.gst_element_set_state)(&self.root, NULL);
        accept(self.api, sink, &self.takes.caps(kind))?;
        self.kind = kind;
        self.start(at)?;
        if playing {
            self.play(true)?;
        }
        Ok(at)
    }

    /// Has a pipeline that forgot everything stand where it was, as it was.
    fn start(&mut self, at: i64) -> Result<(), String> {
        self.goes_on = false;
        *held(&self.laps) = Default::default();
        self.preroll()?;
        for (k, i) in self.tracks.get().into_iter().enumerate() {
            if let Some(i) = i {
                self.track(k, i);
            }
        }
        if at > 0 || self.rate != 1. || self.more != 0 {
            self.seek(at, self.rate);
            // Else it says for a moment that it stands at the start.
            self.preroll()?;
        }
        Ok(())
    }

    /// Lets go of the decoder with all its pictures. What is asked for before `wake` is kept until then.
    pub fn sleep(&mut self) {
        self.asleep = Some(self.position());
        (self.api.gst_element_set_state)(&self.root, NULL);
        let old = held(&self.way.kept).take();
        drop(old);
    }

    /// With the picture where it stands, if it was asleep.
    pub fn wake(&mut self) -> Result<(), String> {
        self.asleep.take().map_or(Ok(()), |at| self.start(at))
    }

    fn position(&self) -> i64 {
        let mut ns = 0;
        (self.api.gst_element_query_position)(&self.root, TIME, &mut ns);
        (ns / MS).max(0)
    }

    pub fn volume(&self, gain: f64) {
        self.gain.as_ref().unwrap_or(&self.root).set(self.api, c"volume", Property::Double(gain.clamp(0., 1.)));
    }

    pub fn seek(&mut self, ms: i64, rate: f64) {
        if self.gain.is_some() || rate <= 0. {
            return;
        }
        self.rate = rate;
        if let Some(at) = &mut self.asleep {
            *at = ms;
            return;
        }
        // What was told before is about what this throws away.
        while (self.api.gst_bus_pop_filtered)(&self.bus, SEGMENT_DONE).is_some() {}
        self.is_read.set(false);
        (self.ahead, self.last) = (0, ms);
        let lasts = |ms: i64| ((ms.max(0).saturating_mul(MS)) as f64 / rate) as u64;
        *held(&self.laps) = (lasts(self.info.duration - ms), lasts(self.info.duration));
        self.go(ms.saturating_mul(MS), FLUSH);
    }

    fn go(&mut self, at: i64, how: u32) -> bool {
        self.goes_on = self.more != 0;
        let how = how | ACCURATE | if self.goes_on { SEGMENT } else { 0 };
        (self.api.gst_element_seek)(&self.root, self.rate, TIME, how, SEEK_SET, at, SEEK_NONE, -1) != 0
    }

    pub fn loops(&mut self, more: i32) {
        self.more = more;
        // Later there would be a gap. Then the first end has one, instead.
        if more != 0
            && !self.goes_on
            && self.asleep.is_none()
            && self.sink.is_some()
            && self.paused.get()
            && self.position() == 0
        {
            self.seek(0, self.rate)
        }
    }

    /// Reads it again from the start while the last pictures are still to be shown. Whether that can't be.
    fn read_on(&mut self) -> bool {
        if !self.is_read.take() {
            return false;
        }
        if self.more == 0 {
            // It was to go on, but no longer is. There is nothing left but the end, which this has told.
            return !self.go(self.info.duration.saturating_mul(MS), 0);
        }
        self.more -= i32::from(self.more > 0);
        let goes = self.go(0, 0);
        self.ahead += u32::from(goes);
        !goes
    }

    pub fn track(&self, k: usize, i: i32) {
        let mut tracks = self.tracks.get();
        tracks[k] = Some(i);
        self.tracks.set(tracks);
        if self.asleep.is_some() {
            return;
        }
        let key = [c"current-audio", c"current-video", c"current-text"][k];
        self.root.set(self.api, key, Property::Int(i));
    }

    fn ended(&self) -> Result<bool, String> {
        let a = self.api;
        let next = || (a.gst_bus_pop_filtered)(&self.bus, EOS_OR_ERROR | SEGMENT_DONE | ELEMENT);
        let is = |m: &gst::Message, name: &CStr| {
            (a.gst_message_get_structure)(m).is_some_and(|s| (a.gst_structure_has_name)(s, name.into()) != 0)
        };
        let Some(message) = std::iter::from_fn(next).find(|m| {
            let is_read = is(m, c"GstMessageSegmentDone");
            self.is_read.set(self.is_read.get() || is_read);
            self.lacks.set(self.lacks.get() || is(m, c"missing-plugin"));
            // The end has no structure.
            (a.gst_message_get_structure)(m).is_none() || is(m, c"GstMessageError")
        }) else {
            return Ok(false);
        };
        let mut error = None;
        if (a.gst_message_get_structure)(&message).is_some() {
            (a.gst_message_parse_error)(&message, &mut error, None);
        }
        error.map_or(Ok(true), |e| Err(e.message()))
    }

    /// The picture it stands at, or the last one that came while it plays.
    fn picture(&self) -> Result<Option<(Picture, Look)>, &'static str> {
        if !self.paused.get() {
            return held(&self.way.failed).take().map_or_else(|| Ok(held(&self.way.kept).take()), Err);
        }
        // Asking for a sample would throw it away.
        let it = self.sink.as_ref().and_then(|s| (self.api.gst_app_sink_try_pull_preroll)(s, 0));
        it.map(|s| self.way.read(s)).transpose()
    }

    pub fn tick(&mut self) -> Result<Tick, String> {
        let position = self.position();
        let again = self.ahead > 0 && position < self.last;
        let mut again = u32::from(again);
        self.ahead -= again;
        self.last = position;
        let picture = match self.picture() {
            // Nothing took the picture yet, so nobody else would ask for another kind.
            Err(why) if self.kind == Kind::Pixels => return Err(format!("A picture can't be read: {why}")),
            Err(_) => {
                self.restart(Kind::Pixels)?;
                // Of the kind before.
                held(&self.way.failed).take();
                self.picture().ok().flatten()
            }
            Ok(picture) => picture,
        };
        let (pixels, look) = picture.map_or_else(Default::default, |(p, l)| (Some(p), l));
        let is_over = self.ended()?;
        let end = is_over || self.read_on();
        if is_over {
            // Those too short to be seen here.
            again += std::mem::take(&mut self.ahead)
        }
        Ok(Tick { position, pixels, look, again, end, late: 0. })
    }
}

fn accept(a: &Api, sink: &Element, caps: &str) -> Result<(), String> {
    let caps = CString::new(caps).map_err(|e| e.to_string())?;
    let caps = (a.gst_caps_from_string)(caps.as_c_str().into()).ok_or("Invalid video caps")?;
    (a.gst_app_sink_set_caps)(sink, &caps);
    Ok(())
}

/// By GStreamer's names: turned clockwise, then mirrored.
fn turned(name: &str) -> Look {
    let (mirrored, angle) = match name.strip_prefix("flip-") {
        Some(rest) => (true, rest),
        None => (false, name),
    };
    let angle = angle.strip_prefix("rotate-").and_then(|a| a.parse().ok()).filter(|a| a % 90 == 0).unwrap_or(0);
    Look { angle, mirrored, ..Default::default() }
}

/// Width to height of its pixels, if it says so.
fn pixel(a: &Api, sample: &Sample) -> Option<(u32, u32)> {
    let format = (a.gst_caps_get_structure)((a.gst_sample_get_caps)(sample)?, 0)?;
    let (mut x, mut y) = (0, 0);
    let told = (a.gst_structure_get_fraction)(format, c"pixel-aspect-ratio".into(), &mut x, &mut y) != 0;
    told.then_some((u32::try_from(x).ok()?, u32::try_from(y).ok()?))
}

fn picture(a: &Api, sample: Owned<Sample>, planes: Option<&Arc<dyn VideoMemory>>) -> Result<Picture, &'static str> {
    let buffer = (a.gst_sample_get_buffer)(&sample).ok_or("it is empty")?;
    let format = (a.gst_sample_get_caps)(&sample).and_then(|c| (a.gst_caps_get_structure)(c, 0)).ok_or("no format")?;
    let (mut w, mut h) = (0, 0);
    (a.gst_structure_get_int)(format, c"width".into(), &mut w);
    (a.gst_structure_get_int)(format, c"height".into(), &mut h);
    if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 8192 * 4320 {
        return Err("a strange size");
    }
    let size = (w as u32, h as u32);
    if let Some(name) = format.text(a, c"drm-format") {
        let mut picture = in_memory(a, buffer, format, &name, size)?;
        if !picture.planes.iter().all(|p| is_written(&p.file, SLOWEST)) {
            return Err("its decoder doesn't finish");
        }
        picture.lease = Box::new(sample);
        return Ok(Picture::Memory(picture));
    }
    let name = format.text(a, c"format").unwrap_or_default();
    match PLANAR.iter().find(|(n, _)| *n == name) {
        Some((_, planar)) => {
            let memory = planes.ok_or("nothing takes planes")?;
            in_planes(a, buffer, format, *planar, size, memory).map(Picture::Filled)
        }
        None => pixels(a, buffer, size).map(Picture::Pixels),
    }
}

/// A decoder in hardware hands out a picture before it is done. That is waited for here, where it holds up only the
/// next one: a large one takes long while the card still has its low clocks.
fn is_written(file: &OwnedFd, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    loop {
        let left = until.saturating_duration_since(Instant::now()).try_into().ok();
        match poll(&mut [PollFd::new(file, PollFlags::IN)], left.as_ref()) {
            Err(Errno::INTR) => (),
            n => return n.is_ok_and(|n| n > 0),
        }
    }
}

/// Has the planes copied to where the GPU reads them. The decoder has its buffer back after it.
fn in_planes(
    a: &Api,
    buffer: &Buffer,
    format: &Structure,
    planar: PlanarFormat,
    size: (u32, u32),
    memory: &Arc<dyn VideoMemory>,
) -> Result<Filled, &'static str> {
    let (video, _) = memory_api().ok_or("no library for planes")?;
    let (matrix, full_range, hdr) = colours(a, video, format, size)?;
    let rows = match (video.gst_buffer_get_video_meta)(buffer) {
        Some(meta) => Rows { offset: meta.offset, stride: meta.stride },
        None => Rows::usual(planar, size),
    };
    let cut = match (a.gst_buffer_get_meta)(buffer, (video.gst_video_crop_meta_api_get_type)()) {
        // The colours have half the width: they can't start in between.
        Some(c) if c.x % 2 != 0 || c.y % 2 != 0 => return Err("it is cut out"),
        Some(c) => ((c.x, c.y), (c.width, c.height)),
        None => ((0, 0), size),
    };
    let bytes = buffer.map(a).ok_or("its memory can't be read")?;
    let planes = rows.of(&bytes, planar, cut).ok_or("strange rows")?;
    let picture = Planar { size: cut.1, format: planar, planes, matrix, full_range, hdr };
    let filled = memory.fill(&picture).ok_or("the GPU doesn't take it")?;
    Ok(Filled { size: cut.1, picture: filled, by: memory.clone() })
}

/// Where the planes are in a buffer.
struct Rows {
    offset: [usize; 4],
    stride: [i32; 4],
}

/// Its corner and its size.
type Part = ((u32, u32), (u32, u32));

/// Planes, bytes of a brightness, and of what is beside each other in a plane of colours.
fn shape(planar: PlanarFormat) -> (usize, usize, usize) {
    match planar {
        PlanarFormat::I420 => (3, 1, 1),
        PlanarFormat::Nv12 => (2, 1, 2),
        PlanarFormat::I010 => (3, 2, 2),
        PlanarFormat::P010 => (2, 2, 4),
    }
}

impl Rows {
    /// As GStreamer has them in a buffer that doesn't say.
    fn usual(planar: PlanarFormat, (width, height): (u32, u32)) -> Self {
        let (count, luma, chroma) = shape(planar);
        let (width, height) = (width as usize, height as usize);
        let rows = [(width * luma).next_multiple_of(4), (width.div_ceil(2) * chroma).next_multiple_of(4)];
        let first = rows[0] * height.next_multiple_of(2);
        let offset = [0, first, first + rows[1] * height.div_ceil(2) * (count - 2), 0];
        let stride = [rows[0], rows[1], rows[1], 0].map(|n| i32::try_from(n).unwrap_or(-1));
        Self { offset, stride }
    }

    /// `None` if a plane isn't all there.
    fn of<'a>(&self, bytes: &'a [u8], planar: PlanarFormat, ((x, y), size): Part) -> Option<[PlanarPlane<'a>; 3]> {
        let (count, luma, chroma) = shape(planar);
        let half = |(a, b): (usize, usize)| (a.div_ceil(2), b.div_ceil(2));
        let (at, size) = ((x as usize, y as usize), (size.0 as usize, size.1 as usize));
        let mut planes = [PlanarPlane::default(); 3];
        for (i, plane) in planes.iter_mut().enumerate().take(count) {
            let ((x, y), (width, height), each) =
                if i == 0 { (at, size, luma) } else { (half(at), half(size), chroma) };
            let (stride, row) = (usize::try_from(self.stride[i]).ok()?, width * each);
            if row == 0 || height == 0 || stride < x * each + row {
                return None;
            }
            let start = self.offset[i].checked_add(y * stride + x * each)?;
            *plane = PlanarPlane {
                bytes: bytes.get(start..start.checked_add(stride * (height - 1) + row)?)?,
                stride: stride as u32,
            };
        }
        Some(planes)
    }
}

/// How the numbers of a picture become colours: its matrix, whether they have the full range, and its light.
type Meaning = (YuvMatrix, bool, Option<Hdr>);

fn colours(a: &Api, video: &VideoApi, format: &Structure, size: (u32, u32)) -> Result<Meaning, &'static str> {
    let mut colours = Colours::default();
    if let Some(name) = format.text(a, c"colorimetry") {
        let name = CString::new(name).map_err(|_| "strange colours")?;
        if (video.gst_video_colorimetry_from_string)(&mut colours, name.as_c_str().into()) == 0 {
            return Err("strange colours");
        }
    }
    let (matrix, full_range) = matrix(&colours, size)?;
    Ok((matrix, full_range, hdr(&colours, || peak(a, format))))
}

/// By GStreamer's numbers. `peak` is only looked for in HDR.
fn hdr(c: &Colours, peak: impl FnOnce() -> Option<f32>) -> Option<Hdr> {
    let curve = match c.transfer {
        14 => HdrCurve::Pq,
        15 => HdrCurve::Hlg,
        _ => return None,
    };
    let primaries = match c.primaries {
        1 => Primaries::Bt709,
        11 => Primaries::P3,
        _ => Primaries::Bt2020,
    };
    Some(Hdr { curve, primaries, peak: peak() })
}

/// The brightest pixel of the video, or else the most that the screen could do on which it was made.
fn peak(a: &Api, format: &Structure) -> Option<f32> {
    // What is brightest in the pictures counts before what the screen they were made on could do.
    let number = |key: &CStr, i: usize| -> Option<u32> { format.text(a, key)?.split(':').nth(i)?.parse().ok() };
    let content = number(c"content-light-level", 0).map(|n| n as f32);
    let content = content.filter(|n| *n > 0.);
    // After three primaries and white, each with x and y, in ten thousandths.
    content.or_else(|| Some(number(c"mastering-display-info", 8)? as f32 / 10_000.).filter(|n| *n > 0.))
}

/// The picture as the decoder wrote it, without a lease yet.
fn in_memory(
    a: &Api,
    buffer: &Buffer,
    format: &Structure,
    name: &str,
    size: (u32, u32),
) -> Result<Dmabuf, &'static str> {
    let (video, memory) = memory_api().ok_or("no libraries for the GPU's memory")?;
    let (ten_bits, modifier) = layout_of(name).ok_or("neither in NV12 nor in P010")?;
    let (matrix, full_range, hdr) = colours(a, video, format, size)?;
    let meta = (video.gst_buffer_get_video_meta)(buffer).ok_or("its rows aren't known")?;
    if meta.planes != 2 || meta.width < size.0 || meta.height < size.1 {
        return Err("other planes than brightness and colour");
    }
    // Of memory that has more than the picture. Only its corner can be drawn.
    let size = match (a.gst_buffer_get_meta)(buffer, (video.gst_video_crop_meta_api_get_type)()) {
        Some(Crop { x: 0, y: 0, width, height, .. }) if *width <= size.0 && *height <= size.1 => (*width, *height),
        Some(_) => return Err("it is cut out"),
        None => size,
    };
    let plane = |i: usize| {
        let (file, offset) = buffer.file(a, memory, meta.offset[i]).ok_or("it isn't in the GPU's memory")?;
        let (Ok(offset), Ok(stride)) = (offset.try_into(), meta.stride[i].try_into()) else {
            return Err("strange rows");
        };
        Ok(DmabufPlane { file, offset, stride })
    };
    let planes = [plane(0)?, plane(1)?];
    Ok(Dmabuf { size, ten_bits, modifier, planes, matrix, full_range, hdr, device: None, lease: Box::new(()) })
}

/// Only what is drawn as GStreamer converts it, so that a video looks the same both ways.
fn matrix(c: &Colours, (_, height): (u32, u32)) -> Result<(YuvMatrix, bool), &'static str> {
    let matrix = match c.matrix {
        0 if height <= 576 => YuvMatrix::Bt601,
        0 | 3 => YuvMatrix::Bt709,
        4 => YuvMatrix::Bt601,
        6 => YuvMatrix::Bt2020,
        _ => return Err("other colours than of BT.601, BT.709 and BT.2020"),
    };
    Ok((matrix, c.range == 1))
}

fn pixels(a: &Api, buffer: &Buffer, (width, height): (u32, u32)) -> Result<Pixels, &'static str> {
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    if buffer.read(a, &mut rgba) != rgba.len() {
        return Err("it is too short");
    }
    for p in rgba.as_chunks_mut::<4>().0 {
        if p[3] != 255 {
            let alpha = u16::from(p[3]);
            for x in &mut p[..3] {
                *x = ((u16::from(*x) * alpha + 127) / 255) as u8
            }
        }
    }
    Ok(Pixels { width, height, rgba: rgba.into() })
}

impl Drop for Stream {
    fn drop(&mut self) {
        // The pipeline's threads end before its parts go.
        (self.api.gst_element_set_state)(&self.root, NULL);
    }
}

/// What tells of audio devices and of cameras. Restarting a provider while a PipeWire sink is opening can block both, so
/// they stay for as long as the process.
///
/// The monitor isn't asked for the audio devices: it would bring in PulseAudio's provider, and without its server that
/// one connects anew for every list, and never closes the pipes and the memory of a connection that failed.
struct Sources {
    audio: Option<Owned<Provider>>,
    cameras: Option<Owned<Monitor>>,
}
static SOURCES: Mutex<Sources> = Mutex::new(Sources { audio: None, cameras: None });

type Waiter = Box<dyn FnOnce() + Send>;
/// Who waits for the next change of the devices.
static WAITING: Mutex<Vec<(u64, Waiter)>> = Mutex::new(Vec::new());

/// Calls `f` once when the devices change, if that can be heard of. `forget` with the number takes it back.
pub fn when_devices_change(f: impl FnOnce() + Send + 'static) -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    waiting().push((id, Box::new(f)));
    id
}

pub fn forget(id: u64) {
    waiting().retain(|(i, _)| *i != id);
}

fn waiting() -> MutexGuard<'static, Vec<(u64, Waiter)>> {
    held(&WAITING)
}

struct Changed;
impl Hear for Changed {
    fn hear() {
        let all = std::mem::take(&mut *waiting());
        all.into_iter().for_each(|(_, tell)| tell());
    }
}

fn provider(a: &Api) -> Option<Owned<Provider>> {
    let provider = (a.gst_device_provider_factory_get_by_name)(c"pipewiredeviceprovider".into())?;
    if (a.gst_device_provider_start)(&provider) == 0 {
        return None;
    }
    (a.gst_device_provider_get_bus)(&provider)?.tell::<Changed>(a);
    Some(provider)
}

fn monitor(a: &Api) -> Option<Owned<Monitor>> {
    let monitor = (a.gst_device_monitor_new)()?;
    (a.gst_device_monitor_add_filter)(&monitor, c"Video/Source".into(), None);
    if (a.gst_device_monitor_start)(&monitor) == 0 {
        return None;
    }
    (a.gst_device_monitor_get_bus)(&monitor)?.tell::<Changed>(a);
    Some(monitor)
}

fn describe(a: &Api, device: &gst::Device, camera: bool) -> Option<Device> {
    let class = (a.gst_device_get_device_class)(device).map(|s| s.copy()).unwrap_or_default();
    let name = (a.gst_device_get_display_name)(device).map(|s| s.copy()).unwrap_or_default();
    let id = (a.gst_device_get_properties)(device).and_then(|p| p.text(a, c"node.name")).unwrap_or_default();
    // The provider also lists cameras and the streams of programs.
    let mode = match &*class {
        _ if camera => 3,
        "Audio/Sink" => 2,
        "Audio/Source" => 1,
        _ => return None,
    };
    if !id.is_empty() {
        return Some(Device { id, name, mode });
    }
    camera.then(|| Device { id: name.clone(), name, mode })
}

/// The devices, and whether their changes will be told.
pub fn devices() -> (Vec<Device>, bool) {
    let Ok(a) = api() else { return (vec![], false) };
    let mut sources = held(&SOURCES);
    let Sources { audio, cameras } = &mut *sources;
    if audio.is_none() {
        *audio = provider(a);
    }
    if cameras.is_none() {
        *cameras = monitor(a);
    }
    let of = |list: Option<Owned<List>>, camera| {
        let list = list.map(Owned::<List>::take).unwrap_or_default();
        list.into_iter().filter_map(move |device| describe(a, &device, camera))
    };
    let sounds = audio.as_ref().and_then(|p| (a.gst_device_provider_get_devices)(p));
    let pictures = cameras.as_ref().and_then(|m| (a.gst_device_monitor_get_devices)(m));
    (of(sounds, false).chain(of(pictures, true)).collect(), audio.is_some() && cameras.is_some())
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::fd::AsRawFd;

    use super::gst::testing::{add, buffer_of, knows_padding, sample_of};
    use super::*;

    #[test]
    fn layouts_have_names() {
        for (ten_bits, layout, name) in [
            (false, 0, "NV12"),
            (false, 0x0200_0000_0000_0001, "NV12:0x0200000000000001"),
            (true, 0, "P010"),
            (true, 0x0200_0000_0000_0001, "P010:0x0200000000000001"),
        ] {
            assert_eq!((&*format_name(ten_bits, layout), layout_of(name)), (name, Some((ten_bits, layout))));
        }
        assert_eq!(["P012", "NV12:1", "P010:0x", "NV12x"].map(layout_of), [None; 4]);
        assert_eq!(Takes::default().caps(Kind::Memory), PLAIN);
        let caps = takes(&[0, 7], false).caps(Kind::Memory);
        assert!(caps.ends_with(PLAIN) && caps.matches("(memory:DMABuf)").count() == 2, "{caps}");
    }

    /// Makes colours of planes itself, where a real one leaves that to the GPU.
    struct Processor(#[expect(dead_code, reason = "makes each another")] u8);

    impl VideoMemory for Processor {
        fn fill(&self, p: &Planar<'_>) -> Option<Box<dyn Any + Send>> {
            let (count, luma, chroma) = shape(p.format);
            // Of a number, 0 to 1.
            let read = |plane: usize, x: usize, y: usize, each: usize, second: usize| {
                let plane = &p.planes[plane];
                let at = y * plane.stride as usize + x * each + second;
                let low = f32::from(plane.bytes[at]);
                match p.format {
                    PlanarFormat::I010 => (low + 256. * f32::from(plane.bytes[at + 1])) / 1023.,
                    PlanarFormat::P010 => (low + 256. * f32::from(plane.bytes[at + 1])) / 64. / 1023.,
                    _ => low / 255.,
                }
            };
            let (kr, kb) = match p.matrix {
                YuvMatrix::Bt601 => (0.299, 0.114),
                YuvMatrix::Bt709 => (0.2126, 0.0722),
                YuvMatrix::Bt2020 => (0.2627, 0.0593),
            };
            let (width, height) = (p.size.0 as usize, p.size.1 as usize);
            let mut rgba = Vec::with_capacity(width * height * 4);
            for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
                let (u, v) = if count == 3 { ((1, 0), (2, 0)) } else { ((1, 0), (1, chroma / 2)) };
                let [u, v] = [u, v].map(|(plane, second)| read(plane, x / 2, y / 2, chroma, second) - 128. / 255.);
                let y = read(0, x, y, luma, 0);
                let (y, u, v) = if p.full_range {
                    (y, u, v)
                } else {
                    ((y - 16. / 255.) * 255. / 219., u * 255. / 224., v * 255. / 224.)
                };
                let (red, blue) = (y + v * 2. * (1. - kr), y + u * 2. * (1. - kb));
                let green = (y - kr * red - kb * blue) / (1. - kr - kb);
                rgba.extend([red, green, blue, 1.].map(|c| (c * 255.).round().clamp(0., 255.) as u8));
            }
            Some(Box::new(Pixels { width: p.size.0, height: p.size.1, rgba: rgba.into() }))
        }
    }

    fn takes(layouts: &[u64], planes: bool) -> Takes {
        let planes = planes.then(|| Arc::new(Processor(0)) as Arc<dyn VideoMemory>);
        Takes { layouts: layouts.iter().map(|l| format_name(false, *l)).collect(), planes }
    }

    #[test]
    fn a_decoder_is_offered_both_depths() {
        struct Deep(Vec<u64>, Vec<u64>);
        impl VideoSurface for Deep {
            fn texture(&self) -> u64 {
                0
            }
            fn show(&self, _: Box<dyn Any>) -> bool {
                false
            }
            fn layouts(&self) -> Vec<u64> {
                self.0.clone()
            }
            fn ten_bit_layouts(&self) -> Vec<u64> {
                self.1.clone()
            }
        }
        let caps = |eight: &[u64], ten: &[u64]| Takes::of(&Deep(eight.to_vec(), ten.to_vec())).caps(Kind::Memory);
        let of = |name: &str| format!("video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format={name};");
        let (nv12, p010) = (of("NV12:0x0000000000000007"), of("P010:0x0000000000000009") + &of("P010"));
        assert_eq!(caps(&[7], &[9, 0]), format!("{nv12}{p010}{PLAIN}"));
        assert_eq!(caps(&[7], &[]), nv12 + PLAIN);
        assert_eq!(caps(&[], &[]), PLAIN);
    }

    #[test]
    #[ignore = "requires GStreamer's good plugins"]
    fn silence_is_a_sound() {
        let s = Stream::open(&silence(), None, Takes::default()).unwrap();
        assert_eq!((s.info.audio, s.info.video, s.info.duration), (1, 0, 10));
    }

    #[test]
    #[ignore = "requires GStreamer with the WebM and VP9 plugins"]
    fn darkness_is_a_video() {
        let mut s = Stream::open(&darkness(), None, Takes::default()).unwrap();
        let Some(Picture::Pixels(p)) = s.tick().unwrap().pixels else { panic!("no picture") };
        assert_eq!((p.width, p.height, &p.rgba[..4]), (256, 256, &[0, 0, 0, 255][..]));
    }

    #[test]
    #[ignore = "requires GStreamer with the WebM and VP9 plugins"]
    fn a_picture_in_8k_is_shown() {
        let url = url::Url::from_file_path(crate::fixture("red_8k.webm")).unwrap();
        let mut s = Stream::open(url.as_str(), None, Takes::default()).unwrap();
        let Some(Picture::Pixels(p)) = s.tick().unwrap().pixels else { panic!("no picture") };
        assert_eq!((p.width, p.height), (7680, 4320));
    }

    #[test]
    fn a_card_that_sleeps_is_left_alone() {
        let cards = std::env::temp_dir().join(format!("dux-cards-{}", std::process::id()));
        let card = |name: &str, driver: &str, state: &str| {
            let device = cards.join(name).join("device");
            std::fs::create_dir_all(device.join("power")).unwrap();
            std::fs::write(device.join("power/runtime_status"), format!("{state}\n")).unwrap();
            _ = std::fs::remove_file(device.join("driver"));
            std::os::unix::fs::symlink(format!("../../../bus/pci/drivers/{driver}"), device.join("driver")).unwrap();
            wakes_one(&cards)
        };
        assert!(!wakes_one(&cards));
        assert!(!card("renderD128", "amdgpu", "active"));
        // It has no node to decode with.
        assert!(!card("card1", "amdgpu", "suspended"));
        assert!(!card("renderD129", "nvidia", "suspended"));
        for driver in ["amdgpu", "radeon", "nouveau", "nvidia-other"] {
            assert!(card("renderD129", driver, "suspended"), "{driver}");
            assert!(!card("renderD129", driver, "active"), "{driver}");
        }
        assert!(card("renderD128", "amdgpu", "suspended"));
        std::fs::remove_dir_all(&cards).unwrap();
    }

    #[test]
    fn a_slow_decoder_is_waited_for() {
        let (file, mut to) = std::io::pipe().unwrap();
        let file = OwnedFd::from(file);
        assert!(!is_written(&file, Duration::from_millis(5)));
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(80));
                to.write_all(b"1")
            });
            assert!(is_written(&file, Duration::from_secs(10)));
        })
    }

    #[test]
    fn kinds_come_in_their_order() {
        use Kind::{Memory, Pixels, Planes};
        let of = |t: &Takes| [Memory, Planes, Pixels].map(|k| t.from(k));
        assert_eq!(of(&takes(&[0], true)), [Memory, Planes, Pixels]);
        assert_eq!(of(&takes(&[], true)), [Planes, Planes, Pixels]);
        assert_eq!(of(&takes(&[0], false)), [Memory, Pixels, Pixels]);
        assert_eq!(of(&takes(&[], false)), [Pixels; 3]);
        let t = takes(&[0], true);
        let planes = format!("video/x-raw,format={{NV12,I420,P010_10LE,I420_10LE}};{PLAIN}");
        assert_eq!(t.caps(Planes), planes);
        assert_eq!(t.caps(Memory), format!("video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=NV12;{planes}"));
        assert_eq!(t.caps(Pixels), PLAIN);
    }

    /// As measured with GStreamer's own converter.
    #[test]
    fn rows_are_where_gstreamer_puts_them() {
        for (format, size, strides, offsets, bytes) in [
            (PlanarFormat::I420, (853, 479), [856, 428, 428], [0, 410_880, 513_600], 616_320),
            (PlanarFormat::Nv12, (853, 479), [856, 856, 0], [0, 410_880, 0], 616_320),
            (PlanarFormat::I010, (853, 479), [1708, 856, 856], [0, 819_840, 1_025_280], 1_230_720),
            (PlanarFormat::P010, (853, 479), [1708, 1708, 0], [0, 819_840, 0], 1_229_760),
            (PlanarFormat::Nv12, (1366, 768), [1368, 1368, 0], [0, 1_050_624, 0], 1_575_936),
            (PlanarFormat::P010, (1366, 768), [2732, 2732, 0], [0, 2_098_176, 0], 3_147_264),
        ] {
            let rows = Rows::usual(format, size);
            let memory = vec![0; bytes];
            let planes = rows.of(&memory, format, ((0, 0), size)).unwrap();
            for (i, plane) in planes.iter().enumerate().take(shape(format).0) {
                assert_eq!((rows.stride[i], rows.offset[i]), (strides[i], offsets[i]), "{format:?} {i}");
                assert_eq!(plane.stride as i32, strides[i]);
            }
            assert_eq!(planes[2].bytes.is_empty(), shape(format).0 == 2);
            assert!(rows.of(&memory[..bytes - strides[1] as usize], format, ((0, 0), size)).is_none(), "{format:?}");
        }
    }

    #[test]
    fn a_part_starts_at_its_corner() {
        let memory: Vec<u8> = (0..96).collect();
        let rows = Rows { offset: [0, 64, 0, 0], stride: [8, 8, 0, 0] };
        let planes = rows.of(&memory, PlanarFormat::Nv12, ((2, 4), (3, 3))).unwrap();
        assert_eq!(planes[0].bytes, &memory[34..53]);
        assert_eq!(planes[1].bytes, &memory[82..94]);
        for (stride, part) in [([4, 8], ((2, 4), (3, 3))), ([-8, 8], ((0, 0), (3, 3))), ([8, 8], ((0, 0), (0, 3)))] {
            let rows = Rows { offset: [0, 64, 0, 0], stride: [stride[0], stride[1], 0, 0] };
            assert!(rows.of(&memory, PlanarFormat::Nv12, part).is_none());
        }
    }

    #[test]
    fn colours_are_those_of_the_conversion() {
        let of = |range, m, transfer, height| {
            matrix(&Colours { range, matrix: m, transfer, primaries: 0 }, (1920, height)).ok()
        };
        assert_eq!(of(0, 0, 0, 576), Some((YuvMatrix::Bt601, false)));
        assert_eq!(of(2, 0, 0, 2160), Some((YuvMatrix::Bt709, false)));
        assert_eq!(of(1, 4, 16, 1080), Some((YuvMatrix::Bt601, true)));
        assert_eq!(of(2, 6, 11, 2160), Some((YuvMatrix::Bt2020, false)));
        // HDR is drawn as it is, as in Qt.
        assert_eq!([of(2, 6, 14, 2160), of(2, 6, 15, 2160)], [Some((YuvMatrix::Bt2020, false)); 2]);
        assert_eq!(of(2, 5, 6, 1080), None);
    }

    /// A sample as a decoder in hardware gives it, and the number of its file. That isn't the GPU's, which only
    /// drawing it would tell.
    fn sample(caps: &str, offset: usize, stride: i32) -> Option<(Owned<Sample>, i32)> {
        const BYTES: usize = 96 * 48 * 2;
        let a = api().ok()?;
        memory_api()?;
        let own = (std::process::id(), std::thread::current().id());
        let path = std::env::temp_dir().join(format!("dux-planes-{own:?}"));
        let mut file = std::fs::File::options().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        file.write_all(&[9; BYTES]).unwrap();
        let fd = file.as_raw_fd();
        let buffer = buffer_of(file.into(), BYTES, (64, 32), [offset, offset + 96 * 40], [stride; 2]);
        let caps = CString::new(caps).unwrap();
        let caps = (a.gst_caps_from_string)(caps.as_c_str().into()).unwrap();
        Some((sample_of(&buffer, &caps), fd))
    }

    const DECODED: &str = "video/x-raw(memory:DMABuf),format=DMA_DRM,width=64,height=32";

    #[test]
    fn a_decoders_memory_is_passed_on_and_held() {
        let caps = format!("{DECODED},drm-format=NV12:0x0200000000000001,colorimetry=bt601");
        let Some((sample, fd)) = sample(&caps, 16, 96) else { return eprintln!("no GStreamer") };
        let Ok(Picture::Memory(p)) = picture(api().unwrap(), sample, None) else { panic!("no memory") };
        assert_eq!((p.size, p.modifier), ((64, 32), 0x0200_0000_0000_0001));
        assert_eq!((p.matrix, p.full_range), (YuvMatrix::Bt601, false));
        assert_eq!(p.planes.each_ref().map(|p| (p.offset, p.stride)), [(16, 96), (16 + 96 * 40, 96)]);
        let file = |fd: i32| std::fs::read_link(format!("/proc/self/fd/{fd}")).ok();
        let decoders = file(fd).unwrap();
        assert!(p.planes.iter().all(|p| p.file.as_raw_fd() != fd && file(p.file.as_raw_fd()).unwrap() == decoders));
        drop(p.planes);
        assert_eq!(file(fd).as_ref(), Some(&decoders), "the lease holds it");
        drop(p.lease);
        assert_ne!(file(fd).as_ref(), Some(&decoders), "the decoder has it back");
    }

    #[test]
    fn the_light_of_hdr_comes_along() {
        const SCREEN: &str = "mastering-display-info=(string)35400:14600:8500:39850:6550:2300:15635:16450:10000000:50";
        let light = |curve, primaries, peak| Some(Hdr { curve, primaries, peak });
        let (pq, hlg, wide) = (HdrCurve::Pq, HdrCurve::Hlg, Primaries::Bt2020);
        for (more, hdr) in [
            ("colorimetry=bt709".into(), None),
            // What isn't HDR stays so, whatever else its file says.
            (format!("colorimetry=bt2020-10,content-light-level=(string)800:200,{SCREEN}"), None),
            (SCREEN.into(), None),
            ("colorimetry=bt2100-pq".into(), light(pq, wide, None)),
            ("colorimetry=bt2100-hlg".into(), light(hlg, wide, None)),
            ("colorimetry=(string)2:6:14:11".into(), light(pq, Primaries::P3, None)),
            ("colorimetry=(string)2:3:14:1".into(), light(pq, Primaries::Bt709, None)),
            (format!("colorimetry=bt2100-pq,{SCREEN}"), light(pq, wide, Some(1000.))),
            (
                format!("colorimetry=bt2100-pq,content-light-level=(string)800:200,{SCREEN}"),
                light(pq, wide, Some(800.)),
            ),
            (format!("colorimetry=bt2100-pq,content-light-level=(string)0:0,{SCREEN}"), light(pq, wide, Some(1000.))),
            ("colorimetry=bt2100-pq,content-light-level=(string)nonsense".into(), light(pq, wide, None)),
        ] {
            let Some((memory, _)) = sample(&format!("{DECODED},drm-format=NV12,{more}"), 0, 96) else {
                return eprintln!("no GStreamer");
            };
            let Ok(Picture::Memory(p)) = picture(api().unwrap(), memory, None) else { panic!("{more}") };
            assert_eq!((p.hdr, p.ten_bits), (hdr, false), "{more}");
            let (deep, _) = sample(&format!("{DECODED},drm-format=P010:0x0200000000000001,{more}"), 0, 128).unwrap();
            let Ok(Picture::Memory(p)) = picture(api().unwrap(), deep, None) else { panic!("{more}") };
            assert_eq!((p.hdr, p.ten_bits, p.modifier), (hdr, true, 0x0200_0000_0000_0001), "{more}");
            // The same picture in planes.
            let plain = format!("video/x-raw,format=NV12,width=64,height=32,{more}");
            let (planes, _) = sample(&plain, 0, 96).unwrap();
            let seen = Arc::new(Light::default());
            let memory: Arc<dyn VideoMemory> = seen.clone();
            assert!(matches!(picture(api().unwrap(), planes, Some(&memory)), Ok(Picture::Filled(_))), "{more}");
            assert_eq!(*seen.0.lock().unwrap(), Some(hdr), "{more}");
        }
    }

    /// Keeps what it was told of the light.
    #[derive(Default)]
    struct Light(Mutex<Option<Option<Hdr>>>);

    impl VideoMemory for Light {
        fn fill(&self, p: &Planar<'_>) -> Option<Box<dyn Any + Send>> {
            *self.0.lock().unwrap() = Some(p.hdr);
            Some(Box::new(()))
        }
    }

    #[test]
    fn what_a_surface_cannot_draw_is_refused_before_it() {
        for (more, why) in [
            ("drm-format=NV12,colorimetry=nonsense", "strange colours"),
            ("drm-format=P012", "neither in NV12 nor in P010"),
        ] {
            let Some((sample, _)) = sample(&format!("{DECODED},{more}"), 0, 96) else {
                return eprintln!("no GStreamer");
            };
            assert_eq!(picture(api().unwrap(), sample, None).err(), Some(why), "{more}");
        }
        let (sample, _) = sample(&format!("{DECODED},drm-format=NV12"), 0, -96).unwrap();
        assert_eq!(picture(api().unwrap(), sample, None).err(), Some("strange rows"));
    }

    fn caps(a: &Api, text: &str) -> Owned<gst::Caps> {
        let text = CString::new(text).unwrap();
        (a.gst_caps_from_string)(text.as_c_str().into()).unwrap()
    }

    /// Without the answer AMD's and Intel's decoders end with an error instead of giving their memory.
    #[test]
    fn a_decoder_hears_that_padding_is_understood() {
        let (Ok(a), Some(_)) = (api(), memory_api()) else { return eprintln!("no GStreamer") };
        let sink = element(a, c"appsink").unwrap();
        (a.gst_element_set_state)(&sink, PAUSED);
        let decoded = caps(a, &format!("{DECODED},drm-format=NV12"));
        assert!(!knows_padding(&sink, &decoded));
        sink.understands_padding(a);
        assert!(knows_padding(&sink, &decoded));
        (a.gst_element_set_state)(&sink, NULL);
    }

    /// Red as RGBA, from a source that says `colours` of its own.
    fn converted(a: &Api, colours: &str, prepared: bool) -> Option<Vec<u8>> {
        let desc = CString::new(format!(
            "videotestsrc num-buffers=1 pattern=red ! video/x-raw,format=NV12,width=64,height=32,colorimetry=(string)2:3:5:1 ! \
             capssetter caps=video/x-raw,colorimetry=(string){colours} ! videoconvert ! video/x-raw,format=RGBA ! \
             appsink name=out"
        ))
        .unwrap();
        let inner = (a.gst_parse_launch)(desc.as_c_str().into(), &mut None)?;
        let root = element(a, c"pipeline").unwrap();
        if prepared {
            root.prepares_parts(a);
        }
        // As `element` does, so that the reference isn't the bin's.
        (a.gst_object_ref_sink)(&inner);
        add(&root, &inner);
        let out = (a.gst_bin_get_by_name)(&root, c"out".into())?;
        (a.gst_element_set_state)(&root, PAUSED);
        let sample = (a.gst_app_sink_try_pull_preroll)(&out, 5_000_000_000);
        let red = sample.map(|s| (a.gst_sample_get_buffer)(&s).unwrap().map(a).unwrap()[..4].to_vec());
        (a.gst_element_set_state)(&root, NULL);
        red
    }

    #[test]
    #[ignore = "requires GStreamer's base and good plugins"]
    fn an_unknown_range_is_the_usual_one() {
        let a = api().unwrap();
        let of = |colours, prepared| converted(a, colours, prepared).unwrap();
        let is_red = |p: &[u8]| p[0] > 250 && p[1] < 5 && p[2] < 5;
        assert!(is_red(&of("2:3:5:1", false)));
        assert!(!is_red(&of("0:3:0:0", false)), "GStreamer sees to it itself now");
        assert!(is_red(&of("0:3:0:0", true)), "{:?}", of("0:3:0:0", true));
        assert!(!is_red(&of("1:3:5:1", true)), "a range that is known stays");
    }

    /// In rows, and what AMD offers first. Others can be given.
    fn common_layouts() -> Vec<u64> {
        let given = std::env::var("DUX_TEST_LAYOUTS").unwrap_or_default();
        let given = given.split_whitespace().map(|l| u64::from_str_radix(l.trim_start_matches("0x"), 16).unwrap());
        [0, 0x0200_0000_1040_1b04, 0x0200_0000_1040_1604, 0x0200_0000_0000_0a04].into_iter().chain(given).collect()
    }

    #[test]
    #[ignore = "requires a GPU with GStreamer's va plugin, and GST_PLUGIN_FEATURE_RANK=vavp9dec:MAX"]
    fn a_decoder_in_hardware_gives_ten_bits() {
        let url = url::Url::from_file_path(crate::fixture("red_hdr.webm")).unwrap();
        let layouts = common_layouts();
        let mut both = takes(&layouts, true);
        both.layouts.extend(layouts.iter().map(|l| format_name(true, *l)));
        let mut s = Stream::open(url.as_str(), None, both).unwrap();
        let Some(Picture::Memory(p)) = s.tick().unwrap().pixels else { panic!("not in the decoder's memory") };
        assert!(p.ten_bits && p.size == (256, 256), "{:?}", p.size);
        assert_eq!(p.hdr, RED_HDR);
        // Where only 8 bits can be drawn from there, they are copied.
        assert_eq!(light_in_planes("red_hdr.webm", &layouts), RED_HDR);
    }

    /// The file has a peak of 800 in its pictures, and of 1000 for the screen that they were made on.
    const RED_HDR: Option<Hdr> = Some(Hdr { curve: HdrCurve::Pq, primaries: Primaries::Bt2020, peak: Some(800.) });

    fn light_in_planes(name: &str, layouts: &[u64]) -> Option<Hdr> {
        let url = url::Url::from_file_path(crate::fixture(name)).unwrap();
        let seen = Arc::new(Light::default());
        let takes = Takes { planes: Some(seen.clone()), ..takes(layouts, false) };
        let mut s = Stream::open(url.as_str(), None, takes).unwrap();
        assert!(matches!(s.tick().unwrap().pixels, Some(Picture::Filled(_))));
        seen.0.lock().unwrap().unwrap()
    }

    #[test]
    #[ignore = "requires GStreamer with the WebM and VP9 plugins"]
    fn a_file_tells_its_light() {
        assert_eq!(light_in_planes("red_hdr.webm", &[]), RED_HDR);
    }

    /// What the decoders of AMD and Intel give goes on without the processor.
    #[test]
    #[ignore = "requires a GPU with GStreamer's va plugin, and GST_PLUGIN_FEATURE_RANK=vah264dec:MAX"]
    fn a_decoder_in_hardware_gives_its_memory() {
        let url = url::Url::from_file_path(crate::fixture("red_256.mp4")).unwrap();
        let mut s = Stream::open(url.as_str(), None, takes(&common_layouts(), true)).unwrap();
        assert_eq!(s.kind, Kind::Memory);
        assert!(matches!(s.tick().unwrap().pixels, Some(Picture::Memory(_))));
        // The same decoder with a converter after it, which has to know the range.
        let mut s = Stream::open(url.as_str(), None, Takes::default()).unwrap();
        let p = red(&mut s, 0).unwrap();
        assert!(p.rgba[0] > 245 && p.rgba[1] < 8 && p.rgba[2] < 8, "{:?}", &p.rgba[..4]);
    }

    /// Plays the 500 ms of red until `until`, and gives the last picture of then.
    fn red(s: &mut Stream, until: i64) -> Option<Pixels> {
        let start = std::time::Instant::now();
        let mut last = None;
        loop {
            assert!(start.elapsed().as_secs() < 5);
            let t = s.tick().unwrap();
            match t.pixels {
                Some(Picture::Pixels(p)) => last = Some(p),
                Some(Picture::Memory(_)) => panic!("nothing here decodes into the GPU's memory"),
                Some(Picture::Filled(p)) => {
                    let (size, p) = (p.size, p.picture.downcast::<Pixels>().unwrap());
                    assert_eq!(size, (p.width, p.height));
                    last = Some(*p);
                }
                None => (),
            }
            if t.end || last.is_some() && t.position >= until {
                return last;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "requires GStreamer with the WebM and VP8 plugins"]
    fn what_is_refused_comes_as_the_next_kind() {
        let url = url::Url::from_file_path(crate::fixture("red.webm")).unwrap();
        let is_red = |p: &Pixels| p.rgba.chunks(4).all(|p| p[0] > 220 && p[1] < 20 && p[2] < 20);
        // Nothing here decodes into the GPU's memory, so planes come though more was offered.
        let mut s = Stream::open(url.as_str(), None, takes(&[0, 0x0200_0000_0000_0001], true)).unwrap();
        assert_eq!(s.kind, Kind::Memory);
        s.play(true).unwrap();
        let p = red(&mut s, 150).unwrap();
        assert!((p.width, p.height) == (64, 32) && is_red(&p), "{:?}", &p.rgba[..4]);
        // Another GPU: planes go on, on that one, and one more for the one before changes nothing.
        let refused = |t: &Takes| Refused { kind: Kind::Planes, by: t.planes.clone() };
        let again = |t: &Takes| Takes { layouts: Vec::new(), planes: t.planes.clone() };
        let (old, new) = (refused(&s.takes), takes(&[], true));
        s.plain(refused(&s.takes), again(&new)).unwrap();
        assert!(s.kind == Kind::Planes && same(s.takes.planes.as_ref(), new.planes.as_ref()));
        assert!(red(&mut s, 200).is_some_and(|p| is_red(&p)));
        s.plain(old, again(&new)).unwrap();
        assert_eq!(s.kind, Kind::Planes);
        // As after a surface refused one of the same: it goes on where it was.
        let at = s.plain(refused(&new), again(&new)).unwrap();
        assert!((150..450).contains(&at) && s.kind == Kind::Pixels && !s.paused.get(), "{at}");
        let after = s.tick().unwrap().position;
        assert!(after >= at - 50, "{after} after {at}");
        // Another of the kind was on its way when that was said.
        s.plain(refused(&new), again(&new)).unwrap();
        assert!(red(&mut s, 400).is_some_and(|p| is_red(&p)));

        // Standing still, the picture comes again, as each of the kinds.
        let mut s = Stream::open(url.as_str(), None, takes(&[0], true)).unwrap();
        drop(s.tick().unwrap());
        for (refused, next, comes) in [
            (Kind::Memory, Kind::Planes, true),
            (Kind::Memory, Kind::Planes, false),
            (Kind::Planes, Kind::Pixels, true),
        ] {
            let by = s.takes.planes.clone();
            assert_eq!(s.plain(Refused { kind: refused, by }, again(&s.takes)).unwrap(), 0);
            assert_eq!((s.kind, s.paused.get()), (next, true));
            assert_eq!(s.tick().unwrap().pixels.map(|p| p.kind()), comes.then_some(next));
        }
    }

    /// With nothing of the pipeline left but what it was told.
    #[test]
    #[ignore = "requires GStreamer with the WebM and VP8 plugins"]
    fn one_that_slept_goes_on_as_it_was_told() {
        let _alone = alone();
        let url = url::Url::from_file_path(crate::fixture("red.webm")).unwrap();
        let mut s = Stream::open(url.as_str(), None, Takes::default()).unwrap();
        let threads = || std::fs::read_dir("/proc/self/task").unwrap().count();
        let sleeps = |s: &mut Stream| {
            let before = threads();
            s.sleep();
            let mut state = 0;
            (s.api.gst_element_get_state)(&s.root, Some(&mut state), None, 0);
            assert!(state == NULL && threads() < before, "{state}, {} threads of {before}", threads());
        };
        plays(&mut s);
        sleeps(&mut s);
        s.seek(0, 1.);
        s.loops(1);
        s.track(0, 0);
        s.wake().unwrap();
        assert!(s.paused.get() && s.tick().unwrap().pixels.is_some(), "its first picture");
        let (pictures, again, ms) = plays(&mut s);
        assert!((pictures, again) == (10, 1) && (900..1200).contains(&ms), "{pictures} {again} {ms}");
        // Where it stood, if nobody says another time. That is its end here.
        s.loops(0);
        s.seek(300, 2.);
        s.preroll().unwrap();
        sleeps(&mut s);
        s.wake().unwrap();
        assert_eq!(s.tick().unwrap().position, 300);
        let (_, again, ms) = plays(&mut s);
        assert!(again == 0 && ms < 250, "{again} {ms}");
        sleeps(&mut s);
        s.wake().unwrap();
        assert!(s.tick().unwrap().position >= 400);
        s.wake().unwrap();
    }

    /// For the tests with FFmpeg's decoders, one of which counts the threads of the process.
    fn alone() -> MutexGuard<'static, ()> {
        static ONE: Mutex<()> = Mutex::new(());
        held(&ONE)
    }

    #[test]
    fn turns_have_names() {
        let of = |angle, mirrored| Look { angle, mirrored, ..Default::default() };
        assert_eq!([turned("rotate-0"), turned("rotate-270")], [of(0, false), of(270, false)]);
        assert_eq!([turned("flip-rotate-0"), turned("flip-rotate-90")], [of(0, true), of(90, true)]);
        assert_eq!([turned("rotate-45"), turned("nonsense")], [of(0, false); 2]);
    }

    /// The file, as a telephone that is held upright writes it: turned by a matrix in its track.
    #[test]
    #[ignore = "requires GStreamer with FFmpeg's decoders"]
    fn a_video_of_a_telephone_is_turned() {
        let _alone = alone();
        let mut file = std::fs::read(crate::fixture("red.mp4")).unwrap();
        let at = file.windows(4).position(|w| w == b"tkhd").unwrap() + 44;
        for (i, n) in [0, 1 << 16, 0, -(1 << 16), 0, 0, 32 << 16, 0, 1 << 30_i32].into_iter().enumerate() {
            file[at + 4 * i..][..4].copy_from_slice(&i32::to_be_bytes(n));
        }
        let path = std::env::temp_dir().join(format!("dux-turned-{}.mp4", std::process::id()));
        std::fs::write(&path, file).unwrap();
        let s = Stream::open(url::Url::from_file_path(&path).unwrap().as_str(), None, Takes::default());
        std::fs::remove_file(path).unwrap();
        let look = s.unwrap().tick().unwrap().look;
        assert_eq!((look.angle, look.mirrored, look.pixel), (90, false, (1, 1)));
    }

    /// Plays to the end. The pictures, the starts from the start, and how many milliseconds it took.
    fn plays(s: &mut Stream) -> (u32, u32, u128) {
        s.play(true).unwrap();
        let (start, mut pictures, mut again) = (std::time::Instant::now(), 0, 0);
        loop {
            let t = s.tick().unwrap();
            pictures += u32::from(t.pixels.is_some());
            again += t.again;
            if t.end {
                return (pictures, again, start.elapsed().as_millis());
            }
            assert!(start.elapsed().as_secs() < 5, "{pictures} pictures, {again} times again");
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
    }

    /// All five pictures of half a second come while nobody asks for them, each at its time.
    #[test]
    #[ignore = "requires GStreamer with the WebM and VP8 plugins"]
    fn pictures_need_no_thread_that_asks() {
        let url = url::Url::from_file_path(crate::fixture("red.webm")).unwrap();
        let s = Stream::open(url.as_str(), None, Takes::default()).unwrap();
        let (to, came) = std::sync::mpsc::channel();
        s.hand_to(move |_, _| to.send(Instant::now()).unwrap());
        s.play(true).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        let times: Vec<_> = came.try_iter().collect();
        assert_eq!(times.len(), 5);
        assert!(times.windows(2).all(|w| w[1] - w[0] > Duration::from_millis(50)), "{times:?}");
    }

    /// Five pictures in half a second each time. One of the files has its pictures in another order than they are shown.
    #[test]
    #[ignore = "requires GStreamer with the WebM and VP8 plugins and FFmpeg's decoders"]
    fn a_loop_has_no_gap_and_loses_nothing() {
        let _alone = alone();
        for name in ["red.webm", "red.mp4", "wide.mp4"] {
            let url = url::Url::from_file_path(crate::fixture(name)).unwrap();
            let open = || Stream::open(url.as_str(), None, Takes::default()).unwrap();
            let mut s = open();
            s.loops(3);
            let (pictures, again, ms) = plays(&mut s);
            assert_eq!((pictures, again), (20, 3), "{name}");
            assert!((1900..2150).contains(&ms), "{name}: {ms} ms");
            // From the middle, and once more only: the end is told as ever.
            s.loops(1);
            s.seek(300, 1.);
            let (pictures, again, ms) = plays(&mut s);
            assert!(again == 1 && (6..=8).contains(&pictures) && (600..850).contains(&ms), "{name}: {pictures} {ms}");
            // It was to go on for ever, and then no longer.
            let mut s = open();
            s.loops(-1);
            s.play(true).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
            s.loops(0);
            let (_, _, ms) = plays(&mut s);
            assert!(ms < 1200, "{name}: {ms} ms");
        }
        let url = url::Url::from_file_path(crate::fixture("silence.wav")).unwrap();
        let mut s = Stream::open(url.as_str(), None, Takes::default()).unwrap();
        s.loops(2);
        let (_, again, ms) = plays(&mut s);
        assert!(again == 2 && (550..750).contains(&ms), "{again} times again, {ms} ms");
    }

    #[test]
    #[ignore = "requires GStreamer with FFmpeg's decoders"]
    fn ffmpeg_starts_few_threads() {
        let _alone = alone();
        let url = url::Url::from_file_path(crate::fixture("red.mp4")).unwrap();
        let mut s = Stream::open(url.as_str(), None, Takes::default()).unwrap();
        assert!(red(&mut s, 0).is_some_and(|p| p.rgba[0] > 220 && p.rgba[1] < 20));
        // They are called `av:h264:df0` and so on.
        let names = std::fs::read_dir("/proc/self/task").unwrap().map(|t| t.unwrap().path().join("comm"));
        let theirs = names.filter(|n| std::fs::read_to_string(n).is_ok_and(|n| n.starts_with("av:"))).count();
        let cores = std::thread::available_parallelism().unwrap().get();
        assert!((1..=cores.min(8)).contains(&theirs), "{theirs} threads on {cores} cores");
    }

    #[test]
    #[ignore = "requires a PipeWire output"]
    fn device_snapshots() {
        for _ in 0..3 {
            let (devices, told) = super::devices();
            assert!(told);
            assert!(devices.iter().any(|d| d.mode == 2 && !d.id.is_empty()));
        }
    }
}
