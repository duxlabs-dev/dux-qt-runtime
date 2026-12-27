//! The part of GStreamer 1.x and GLib 2 that `linux.rs` uses, loaded at run time. What owns a reference, what lends
//! one and what may be null is in the types here, so that calling needs no `unsafe`.
#![allow(unsafe_code)]

use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ops::Deref;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use libloading::Library;

// The app library depends on GStreamer core, GObject and GLib. Keep the
// handle alive process-wide, including after the last engine has gone.
macro_rules! api {
    ($Api:ident $library:literal safe { $($name:ident($($arg:tt)*) $(-> $res:ty)?;)+ } unsafe { $($raw:ident($($raw_arg:tt)*) $(-> $raw_res:ty)?;)* }) => {
        pub struct $Api {
            _lib: Library,
            $(pub $name: extern "C" fn($($arg)*) $(-> $res)?,)+
            $($raw: unsafe extern "C" fn($($raw_arg)*) $(-> $raw_res)?,)*
        }

        impl $Api {
            fn load() -> Option<Self> {
                // SAFETY: the system's library, which starts nothing on its own.
                let lib = unsafe { Library::new($library) }.ok()?;
                Some(Self {
                    // SAFETY: each has the signature of the 1.x or GLib 2 header. It asks no more of its caller than
                    // the types say: the functions look at the class of an object themselves.
                    $($name: *unsafe { lib.get(concat!(stringify!($name), "\0").as_bytes()) }.ok()?,)+
                    // SAFETY: as above, but for what the calls below say.
                    $($raw: *unsafe { lib.get(concat!(stringify!($raw), "\0").as_bytes()) }.ok()?,)*
                    _lib: lib,
                })
            }
        }
    };
}

api! {
    Api "libgstapp-1.0.so.0" safe {
        gst_registry_get() -> Option<&'static Registry>;
        gst_registry_scan_path(&Registry, Text<'_>) -> i32;
        gst_registry_get_feature_list_by_plugin(&Registry, Text<'_>) -> Option<Owned<List<Feature>>>;
        gst_plugin_load_file(Text<'_>, Option<&mut Option<Owned<Error>>>) -> Option<Owned<Plugin>>;
        gst_registry_lookup_feature(&Registry, Text<'_>) -> Option<Owned<Feature>>;
        gst_plugin_feature_set_rank(&Feature, u32);
        gst_plugin_feature_get_rank(&Feature) -> u32;
        gst_parse_launch(Text<'_>, &mut Option<Owned<Error>>) -> Option<Owned<Element>>;
        gst_element_factory_make(Text<'_>, Option<Text<'_>>) -> Option<Owned<Element>>;
        gst_object_ref_sink(&Element) -> *mut c_void;
        gst_bin_get_by_name(&Element, Text<'_>) -> Option<Owned<Element>>;
        gst_element_get_bus(&Element) -> Option<Owned<Bus>>;
        gst_element_set_state(&Element, i32) -> i32;
        gst_element_get_state(&Element, Option<&mut i32>, Option<&mut i32>, u64) -> i32;
        gst_element_query_duration(&Element, i32, &mut i64) -> i32;
        gst_element_query_position(&Element, i32, &mut i64) -> i32;
        gst_element_seek(&Element, f64, i32, u32, i32, i64, i32, i64) -> i32;
        gst_bus_pop_filtered(&Bus, u32) -> Option<Owned<Message>>;
        gst_message_parse_error(&Message, &mut Option<Owned<Error>>, Option<&mut Option<Owned<c_char>>>);
        gst_message_get_structure(&Message) -> Option<&Structure>;
        gst_structure_get_int(&Structure, Text<'_>, &mut i32) -> i32;
        gst_structure_get_fraction(&Structure, Text<'_>, &mut i32, &mut i32) -> i32;
        gst_caps_get_structure(&Caps, u32) -> Option<&Structure>;
        gst_caps_from_string(Text<'_>) -> Option<Owned<Caps>>;
        gst_element_get_static_pad(&Element, Text<'_>) -> Option<Owned<Element>>;
        gst_object_get_name(&Element) -> Option<Owned<c_char>>;
        gst_element_get_factory(&Element) -> Option<&Element>;
        gst_event_get_structure(&Event) -> Option<&Structure>;
        gst_event_parse_caps(&Event, &mut Option<&Caps>);
        gst_event_parse_segment(&Event, &mut Option<&Segment>);
        gst_event_new_segment(&Segment) -> Option<Owned<Event>>;
        gst_event_parse_tag(&Event, &mut Option<&Tags>);
        gst_pad_get_sticky_event(&Element, u32, u32) -> Option<Owned<Event>>;
        gst_tag_list_get_string(&Tags, Text<'_>, &mut Option<Owned<c_char>>) -> i32;
        gst_event_new_caps(&Caps) -> Option<Owned<Event>>;
        gst_mini_object_copy(&Caps) -> Option<Owned<Caps>>;
        gst_caps_set_value(&Caps, Text<'_>, &Value);
        gst_util_set_object_arg(&Element, Text<'_>, Text<'_>);
        gst_query_get_structure(&Query) -> Option<&Structure>;
        gst_structure_has_name(&Structure, Text<'_>) -> i32;
        gst_query_add_allocation_meta(&Query, usize, Option<&Structure>);
        gst_buffer_find_memory(&Buffer, usize, usize, &mut u32, &mut u32, &mut usize) -> i32;
        gst_buffer_peek_memory(&Buffer, u32) -> Option<&Memory>;
        gst_memory_get_sizes(&Memory, Option<&mut usize>, Option<&mut usize>) -> usize;
        gst_buffer_get_meta(&Buffer, usize) -> Option<&Crop>;
        gst_app_sink_set_caps(&Element, &Caps);
        gst_app_sink_try_pull_sample(&Element, u64) -> Option<Owned<Sample>>;
        gst_app_sink_try_pull_preroll(&Element, u64) -> Option<Owned<Sample>>;
        gst_sample_get_caps(&Sample) -> Option<&Caps>;
        gst_sample_get_buffer(&Sample) -> Option<&Buffer>;
        gst_buffer_new_allocate(Option<&c_void>, usize, Option<&c_void>) -> Option<Owned<Buffer>>;
        gst_app_src_push_buffer(&Element, Owned<Buffer>) -> i32;
        gst_app_src_end_of_stream(&Element) -> i32;
        gst_device_monitor_new() -> Option<Owned<Monitor>>;
        gst_device_monitor_add_filter(&Monitor, Text<'_>, Option<&Caps>) -> u32;
        gst_device_monitor_start(&Monitor) -> i32;
        gst_device_monitor_get_bus(&Monitor) -> Option<Owned<Bus>>;
        gst_device_monitor_get_devices(&Monitor) -> Option<Owned<List>>;
        gst_device_provider_factory_get_by_name(Text<'_>) -> Option<Owned<Provider>>;
        gst_device_provider_start(&Provider) -> i32;
        gst_device_provider_get_bus(&Provider) -> Option<Owned<Bus>>;
        gst_device_provider_get_devices(&Provider) -> Option<Owned<List>>;
        gst_device_get_device_class(&Device) -> Option<Owned<c_char>>;
        gst_device_get_display_name(&Device) -> Option<Owned<c_char>>;
        gst_device_get_properties(&Device) -> Option<Owned<Structure>>;
        g_value_init(&mut Value, usize) -> *mut c_void;
        g_value_set_boolean(&mut Value, i32);
        g_value_set_int(&mut Value, i32);
        g_value_get_int(&Value) -> i32;
        g_value_set_uint(&mut Value, u32);
        g_value_set_double(&mut Value, f64);
        g_value_set_string(&mut Value, Option<Text<'_>>);
        g_value_set_object(&mut Value, Option<&Element>);
        g_value_unset(&mut Value);
        g_object_set_property(&Element, Text<'_>, &Value);
        g_object_get_property(&Element, Text<'_>, &mut Value);
    }
    unsafe {
        gst_init_check(Option<&mut i32>, Option<&mut *mut *mut c_char>, Option<&mut Option<Owned<Error>>>) -> i32;
        gst_app_sink_set_callbacks(&Element, &Callbacks, Option<NonNull<c_void>>, Option<Forget>);
        gst_bus_set_sync_handler(&Bus, Option<Handler>, Option<&c_void>, Option<&c_void>);
        gst_structure_get_string(NonNull<Structure>, Text<'_>) -> Option<NonNull<c_char>>;
        gst_pad_add_probe(&Element, u32, Probe, Option<NonNull<c_void>>, Option<Forget>) -> usize;
        g_signal_connect_data(&Element, Text<'_>, Added, Option<&c_void>, Option<&c_void>, i32) -> usize;
        gst_buffer_map(&Buffer, &mut Map, u32) -> i32;
        gst_buffer_unmap(&Buffer, &mut Map);
        gst_buffer_extract(&Buffer, usize, *mut c_void, usize) -> usize;
        gst_buffer_fill(&Buffer, usize, *const c_void, usize) -> usize;
        gst_object_unref(NonNull<c_void>);
        gst_mini_object_unref(NonNull<c_void>);
        gst_structure_free(NonNull<c_void>);
        g_list_free(NonNull<c_void>);
        g_free(NonNull<c_void>);
        g_error_free(NonNull<c_void>);
    }
}

api! {
    VideoApi "libgstvideo-1.0.so.0" safe {
        gst_video_meta_api_get_type() -> usize;
        gst_buffer_get_video_meta(&Buffer) -> Option<&VideoMeta>;
        gst_video_crop_meta_api_get_type() -> usize;
        gst_video_colorimetry_from_string(&mut Colours, Text<'_>) -> i32;
    } unsafe {}
}

api! {
    MemoryApi "libgstallocators-1.0.so.0" safe {
        gst_is_dmabuf_memory(&Memory) -> i32;
        gst_dmabuf_memory_get_fd(&Memory) -> i32;
    } unsafe {}
}

/// What looks into the GPU's memory. Players without a picture don't load it.
pub fn memory_api() -> Option<&'static (VideoApi, MemoryApi)> {
    static API: OnceLock<Option<(VideoApi, MemoryApi)>> = OnceLock::new();
    API.get_or_init(|| Some((VideoApi::load()?, MemoryApi::load()?))).as_ref()
}

pub fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    static RANKED: AtomicBool = AtomicBool::new(false);
    let api = API.get_or_init(|| Api::load().filter(|a| a.start(super::plugins::list())));
    let api = api.as_ref().ok_or_else(|| "GStreamer 1.x with libgstapp is unavailable".to_owned())?;
    // Only once it is there, as what this lets go of asks for it again.
    if !RANKED.load(Ordering::Relaxed) && !RANKED.swap(true, Ordering::Relaxed) {
        super::plugins::prefer(api);
    }
    Ok(api)
}

/// Has the plugins looked through, as the environment says, and the list of them written. For a process of its own.
pub fn list_plugins() -> bool {
    Api::load().is_some_and(|a| a.start(false))
}

impl Api {
    /// With `as_listed` the list of plugins is taken as it is, if there is one.
    fn start(&self, as_listed: bool) -> bool {
        let words = [c"", c"--gst-disable-registry-update"].map(|w| w.as_ptr().cast_mut());
        let mut all = [words[0], words[1], std::ptr::null_mut()];
        let (mut count, mut first) = (2, all.as_mut_ptr());
        let (count, first) = if as_listed { (Some(&mut count), Some(&mut first)) } else { (None, None) };
        // SAFETY: so many words, with a null after them. It moves the pointers to them, and never writes to the words.
        unsafe { (self.gst_init_check)(count, first, None) != 0 }
    }
}

type Release = unsafe extern "C" fn(NonNull<c_void>);

pub trait Foreign {
    fn release(api: &Api) -> Release;
}

/// The one strong reference to a `T`, or all of it if it has no count.
#[repr(transparent)]
pub struct Owned<T: Foreign>(NonNull<T>);

impl<T: Foreign> Deref for Owned<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: it lives for as long as the reference to it is held.
        unsafe { self.0.as_ref() }
    }
}

impl<T: Foreign> Drop for Owned<T> {
    fn drop(&mut self) {
        let Ok(api) = api() else { return };
        // SAFETY: the reference is this one's to give back, with the function for its type.
        unsafe { T::release(api)(self.0.cast()) }
    }
}

macro_rules! foreign {
    ($($name:ident $release:ident),+) => { $(
        #[repr(C)]
        pub struct $name([u8; 0], PhantomData<*mut c_void>);

        impl Foreign for $name {
            fn release(api: &Api) -> Release {
                api.$release
            }
        }
    )+ };
}
foreign! {
    Element gst_object_unref, Bus gst_object_unref, Monitor gst_object_unref, Provider gst_object_unref,
    Device gst_object_unref, Message gst_mini_object_unref, Caps gst_mini_object_unref, Sample gst_mini_object_unref,
    Buffer gst_mini_object_unref, Tags gst_mini_object_unref, Memory gst_mini_object_unref,
    Query gst_mini_object_unref, Event gst_mini_object_unref, Structure gst_structure_free,
    Plugin gst_object_unref, Feature gst_object_unref
}

// SAFETY: a GstSample counts its references atomically, and nobody writes to one that was given out.
unsafe impl Send for Owned<Sample> {}

/// GstVideoColorimetry: range, matrix, transfer function and primaries, by GStreamer's numbers.
#[repr(C)]
#[derive(Default)]
pub struct Colours {
    pub range: i32,
    pub matrix: i32,
    pub transfer: i32,
    pub primaries: i32,
}

/// The start of a GstVideoMeta: where in a buffer the planes of its picture are.
#[repr(C)]
pub struct VideoMeta {
    flags: u32,
    info: *const c_void,
    buffer: *const c_void,
    frame_flags: u32,
    format: i32,
    id: i32,
    pub width: u32,
    pub height: u32,
    pub planes: u32,
    pub offset: [usize; 4],
    pub stride: [i32; 4],
}

/// A GstVideoCropMeta: what of the memory is the picture.
#[repr(C)]
pub struct Crop {
    flags: u32,
    info: *const c_void,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// A GstMapInfo.
#[repr(C)]
struct Map {
    memory: *const c_void,
    flags: u32,
    data: *const u8,
    size: usize,
    more: [usize; 9],
}

/// The bytes of a buffer, for as long as this lives.
pub struct Mapped<'a> {
    api: &'a Api,
    buffer: &'a Buffer,
    map: Map,
}

impl Deref for Mapped<'_> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        if self.map.data.is_null() {
            return &[];
        }
        // SAFETY: mapped to be read, so there are so many bytes, and nobody writes to them until it is unmapped.
        unsafe { std::slice::from_raw_parts(self.map.data, self.map.size) }
    }
}

impl Drop for Mapped<'_> {
    fn drop(&mut self) {
        // SAFETY: what gst_buffer_map filled in, for the same buffer, and once.
        unsafe { (self.api.gst_buffer_unmap)(self.buffer, &mut self.map) }
    }
}

/// A GstPadProbeCallback.
type Probe = extern "C" fn(&Element, &ProbeInfo, Option<NonNull<c_void>>) -> i32;
/// A GDestroyNotify.
type Forget = extern "C" fn(NonNull<c_void>);

/// The start of a GstPadProbeInfo.
#[repr(C)]
struct ProbeInfo {
    kind: u32,
    id: usize,
    /// What the probe is called for, which it may replace.
    data: Cell<Option<NonNull<c_void>>>,
}

const EVENTS_ON_THE_WAY_DOWN: u32 = 1 << 6;
const FLUSHES: u32 = 1 << 8;
const QUERIES_ON_THE_WAY_DOWN: u32 = 1 << 9 | 1 << 12;
const GO_ON: i32 = 1;
const ANSWERED: i32 = 4;

/// Says what a decoder asks before it makes buffers: that rows may be longer than the picture. Without that it copies
/// each picture to have them short.
extern "C" fn padding(_: &Element, info: &ProbeInfo, _: Option<NonNull<c_void>>) -> i32 {
    let (Some(query), Ok(api), Some((video, _))) = (info.data.get(), api(), memory_api()) else { return GO_ON };
    // SAFETY: a probe for queries is called with one, which lives for the call.
    let query = unsafe { query.cast::<Query>().as_ref() };
    let is_it = |s| (api.gst_structure_has_name)(s, c"GstQueryAllocation".into()) != 0;
    if !(api.gst_query_get_structure)(query).is_some_and(is_it) {
        return GO_ON;
    }
    (api.gst_query_add_allocation_meta)(query, (video.gst_video_meta_api_get_type)(), None);
    ANSWERED
}

/// Many MP4 files don't say whether black is 0 or 16, and decoders in hardware pass that on. GStreamer then takes it for
/// 0, which looks washed out. Everybody else takes it for 16.
extern "C" fn usual_range(_: &Element, info: &ProbeInfo, _: Option<NonNull<c_void>>) -> i32 {
    let (Some(old), Ok(api)) = (info.data.get(), api()) else { return GO_ON };
    // SAFETY: a probe for events is called with one, which lives until it is replaced below.
    let event = unsafe { old.cast::<Event>().as_ref() };
    let is_caps = |s| (api.gst_structure_has_name)(s, c"GstEventCaps".into()) != 0;
    if (api.gst_event_get_structure)(event).is_some_and(is_caps)
        && let Some(new) = with_range(api, event)
    {
        info.replace(old, new)
    }
    GO_ON
}

impl ProbeInfo {
    fn replace(&self, old: NonNull<c_void>, new: Owned<Event>) {
        self.data.set(Some(ManuallyDrop::new(new).0.cast()));
        // The probe was given the reference to what it replaces.
        drop(Owned::<Event>(old.cast()));
    }
}

/// The start of a GstSegment: which times of the media are shown from which time of the pipeline, its `base`, on.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Segment {
    flags: u32,
    rate: f64,
    applied_rate: f64,
    format: i32,
    base: u64,
    more: [u64; 10],
}

/// When the media starts again, in nanoseconds of the pipeline since the last seek, and then after how many each time.
pub type Laps = Mutex<(u64, u64)>;

/// What came to one sink since the last seek.
struct Track {
    laps: Arc<Laps>,
    /// How often it was at the end, whether that was just now, and what this start is told too early.
    done: Mutex<(u64, bool, u64)>,
}

/// Those who read MP4 files say that it starts again after the last picture they read. With pictures that refer to
/// later ones, that isn't the last to be shown, and those after it would be skipped. Each sink also has to hear the same
/// time, or picture and sound drift apart.
extern "C" fn on_time(_: &Element, info: &ProbeInfo, track: Option<NonNull<c_void>>) -> i32 {
    let (Some(old), Some(track), Ok(api)) = (info.data.get(), track, api()) else { return GO_ON };
    // SAFETY: a probe for events is called with one, which lives until it is replaced below.
    let event = unsafe { old.cast::<Event>().as_ref() };
    // SAFETY: what `keeps_time` gave with this callback, for as long as that is there.
    let track = unsafe { track.cast::<Track>().as_ref() };
    let Some(what) = (api.gst_event_get_structure)(event) else { return GO_ON };
    let is = |name: &CStr| (api.gst_structure_has_name)(what, name.into()) != 0;
    let mut done = super::held(&track.done);
    let (times, fresh, early) = &mut *done;
    if is(c"GstEventFlushStop") {
        *done = (0, false, 0);
    } else if is(c"GstEventSegmentDone") {
        (*times, *fresh) = (*times + 1, true);
    } else if *times > 0 && is(c"GstEventSegment") {
        let mut segment = None;
        (api.gst_event_parse_segment)(event, &mut segment);
        let Some(mut segment) = segment.copied() else { return GO_ON };
        if std::mem::take(fresh) {
            let (first, each) = *super::held(&track.laps);
            *early = (first + (*times - 1) * each).saturating_sub(segment.base);
        }
        segment.base += *early;
        if let Some(new) = (api.gst_event_new_segment)(&segment) {
            info.replace(old, new)
        }
    }
    GO_ON
}

extern "C" fn forget_track(track: NonNull<c_void>) {
    // SAFETY: `keeps_time` made it of a box, and GLib tells once that it is no longer needed.
    drop(unsafe { Box::from_raw(track.cast::<Track>().as_ptr()) });
}

fn with_range(api: &Api, event: &Event) -> Option<Owned<Event>> {
    let mut caps = None;
    (api.gst_event_parse_caps)(event, &mut caps);
    let format = (api.gst_caps_get_structure)(caps?, 0)?;
    let is_rgb = format.text(api, c"format").is_none_or(|f| ["RGB", "BGR", "GBR"].iter().any(|n| f.contains(n)));
    let colours = format.text(api, c"colorimetry")?;
    // Range, matrix, transfer function and primaries.
    let rest = colours.strip_prefix("0:").filter(|_| !is_rgb)?;
    let caps = (api.gst_mini_object_copy)(caps?)?;
    let colours = CString::new(format!("2:{rest}")).ok()?;
    let mut value = Value::new(api, STRING);
    (api.g_value_set_string)(&mut value, Some(colours.as_c_str().into()));
    (api.gst_caps_set_value)(&caps, c"colorimetry".into(), &value);
    (api.gst_event_new_caps)(&caps)
}

/// A GstAppSinkCallbacks, of which one is used.
#[repr(C)]
struct Callbacks {
    end: Option<NonNull<c_void>>,
    preroll: Option<NonNull<c_void>>,
    sample: extern "C" fn(&Element, Option<NonNull<c_void>>) -> i32,
    /// Later versions have an event and an allocation in the first two.
    more: [Option<NonNull<c_void>>; 4],
}

/// Hears of each picture on the thread that brought it to its sink.
pub trait Watch: Send + Sync {
    fn came(&self, sink: &Element);
}

extern "C" fn came<W: Watch>(sink: &Element, to: Option<NonNull<c_void>>) -> i32 {
    const OK: i32 = 0;
    if let Some(to) = to {
        // SAFETY: what `tells` gave with this callback, for as long as that is there.
        let to = unsafe { to.cast::<Arc<W>>().as_ref() };
        to.came(sink)
    }
    OK
}

extern "C" fn forget_watch<W: Watch>(to: NonNull<c_void>) {
    // SAFETY: `tells` made it of a box, and GStreamer tells once that it is no longer needed.
    drop(unsafe { Box::from_raw(to.cast::<Arc<W>>().as_ptr()) });
}

/// For the signal `deep-element-added` of a GstBin.
type Added = extern "C" fn(&Element, &Element, &Element, Option<&c_void>);

/// FFmpeg's decoders start up to 16 threads, and each has pictures of its own: 12 MB of them in 4K. With 8 they still
/// decode 4K60 at 80 Mbit/s twice as fast as it plays, on eight slow cores.
const DECODERS: usize = 8;

extern "C" fn prepare(_: &Element, _: &Element, added: &Element, _: Option<&c_void>) {
    let Ok(api) = api() else { return };
    let kind = (api.gst_element_get_factory)(added).and_then(|f| (api.gst_object_get_name)(f));
    let kind = kind.map(|name| name.copy()).unwrap_or_default();
    if kind.starts_with("videoconvert") {
        added.takes_usual_range(api);
    }
    if kind.starts_with("avdec_") {
        let cores = std::thread::available_parallelism().map_or(DECODERS, usize::from);
        let threads = CString::new(cores.min(DECODERS).to_string()).unwrap_or_default();
        // Those without the property, which are for sound, are left as they are.
        (api.gst_util_set_object_arg)(added, c"max-threads".into(), threads.as_c_str().into());
    }
}

impl Element {
    /// Sees to what a playbin will make: decoders start no more threads than they need, and converters know the range.
    pub fn prepares_parts(&self, api: &Api) {
        // SAFETY: a playbin has the signal, with these arguments, and the callback needs no data.
        unsafe { (api.g_signal_connect_data)(self, c"deep-element-added".into(), prepare, None, None, 0) };
    }

    /// Has a converter take a range that isn't known for the usual one, 16 to 235.
    pub fn takes_usual_range(&self, api: &Api) {
        if let Some(pad) = (api.gst_element_get_static_pad)(self, c"sink".into()) {
            // SAFETY: as below.
            unsafe { (api.gst_pad_add_probe)(&pad, EVENTS_ON_THE_WAY_DOWN, usual_range, None, None) };
        }
    }

    /// Has an appsink tell of the pictures it shows, but not of the one it stands at.
    pub fn tells<W: Watch + 'static>(&self, api: &Api, to: &Arc<W>) {
        let calls = Callbacks { end: None, preroll: None, sample: came::<W>, more: [None; 4] };
        let to = NonNull::from(Box::leak(Box::new(to.clone()))).cast();
        // SAFETY: an appsink, which copies the callbacks. They get what they expect, which `forget_watch` takes back.
        unsafe { (api.gst_app_sink_set_callbacks)(self, &calls, Some(to), Some(forget_watch::<W>)) };
    }

    /// Has a sink start again on time, when what comes to it does so without a stop.
    pub fn keeps_time(&self, api: &Api, laps: &Arc<Laps>) {
        if let Some(pad) = (api.gst_element_get_static_pad)(self, c"sink".into()) {
            let track = Box::new(Track { laps: laps.clone(), done: Mutex::default() });
            let track = NonNull::from(Box::leak(track)).cast();
            let what = EVENTS_ON_THE_WAY_DOWN | FLUSHES;
            // SAFETY: the callback gets what it expects, which `forget_track` takes back.
            unsafe { (api.gst_pad_add_probe)(&pad, what, on_time, Some(track), Some(forget_track)) };
        }
    }

    /// What the file says about how its pictures are turned, as it came to this sink.
    pub fn orientation(&self, api: &Api) -> Option<String> {
        const TAGS: u32 = 80 << 8 | 2 | 4 | 8 | 16;
        let pad = (api.gst_element_get_static_pad)(self, c"sink".into())?;
        let events = (0..).map_while(|i| (api.gst_pad_get_sticky_event)(&pad, TAGS, i));
        events.fold(None, |found, event| {
            let (mut tags, mut text) = (None, None);
            (api.gst_event_parse_tag)(&event, &mut tags);
            (api.gst_tag_list_get_string)(tags?, c"image-orientation".into(), &mut text);
            text.map(|t| t.copy()).or(found)
        })
    }

    /// Has a sink take pictures with padding, which `gst_buffer_get_video_meta` then tells of.
    pub fn understands_padding(&self, api: &Api) {
        if let Some(pad) = (api.gst_element_get_static_pad)(self, c"sink".into()) {
            // SAFETY: the callback needs no data, and stays for as long as the process, as this library does.
            unsafe { (api.gst_pad_add_probe)(&pad, QUERIES_ON_THE_WAY_DOWN, padding, None, None) };
        }
    }
}

impl Buffer {
    /// Its bytes, without a copy if they are in one piece.
    pub fn map<'a>(&'a self, api: &'a Api) -> Option<Mapped<'a>> {
        const READ: u32 = 1;
        let mut map = Map { memory: std::ptr::null(), flags: 0, data: std::ptr::null(), size: 0, more: [0; 9] };
        // SAFETY: a live buffer and room for what it says. It is unmapped when the result goes.
        (unsafe { (api.gst_buffer_map)(self, &mut map, READ) } != 0).then_some(Mapped { api, buffer: self, map })
    }

    /// The file with the GPU's memory that has this byte, and where in the file it is.
    pub fn file(&self, api: &Api, memory: &MemoryApi, byte: usize) -> Option<(OwnedFd, usize)> {
        let (mut index, mut length, mut skip, mut start) = (0, 0, 0, 0);
        if (api.gst_buffer_find_memory)(self, byte, 1, &mut index, &mut length, &mut skip) == 0 {
            return None;
        }
        let part = (api.gst_buffer_peek_memory)(self, index)?;
        if (memory.gst_is_dmabuf_memory)(part) == 0 {
            return None;
        }
        (api.gst_memory_get_sizes)(part, Some(&mut start), None);
        let fd = (memory.gst_dmabuf_memory_get_fd)(part);
        if fd < 0 {
            return None;
        }
        // SAFETY: the memory has it open for as long as it lives, and the buffer holds the memory.
        let fd = unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned().ok()?;
        Some((fd, start + skip))
    }
}

// SAFETY: a GstDeviceMonitor may be used from any thread.
unsafe impl Send for Owned<Monitor> {}
// SAFETY: as may a GstDeviceProvider.
unsafe impl Send for Owned<Provider> {}

/// A GstBusSyncHandler.
type Handler = extern "C" fn(&Bus, Owned<Message>, Option<&c_void>) -> i32;
const DROP: i32 = 0;

/// Who hears of messages, on the thread that sends them.
pub trait Hear {
    fn hear();
}

impl Bus {
    /// Has `H` told of each message from now on, which nobody else gets.
    pub fn tell<H: Hear>(&self, api: &Api) {
        extern "C" fn handler<H: Hear>(_: &Bus, message: Owned<Message>, _: Option<&c_void>) -> i32 {
            drop(message);
            H::hear();
            DROP
        }
        // SAFETY: a handler that answers GST_BUS_DROP owns the message. This one needs no data, and stays for as long as
        // the process, as this library does.
        unsafe { (api.gst_bus_set_sync_handler)(self, Some(handler::<H>), None, None) }
    }
}

impl Foreign for c_char {
    fn release(api: &Api) -> Release {
        api.g_free
    }
}

/// A borrowed string that ends with a zero.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Text<'a>(NonNull<c_char>, PhantomData<&'a CStr>);

impl<'a> From<&'a CStr> for Text<'a> {
    fn from(s: &'a CStr) -> Self {
        Self(NonNull::from(s).cast(), PhantomData)
    }
}

impl Text<'_> {
    fn copy(self) -> String {
        // SAFETY: it is only made of strings that live as long as it.
        unsafe { CStr::from_ptr(self.0.as_ptr()) }.to_string_lossy().into_owned()
    }
}

impl Owned<c_char> {
    pub fn copy(&self) -> String {
        Text(self.0, PhantomData).copy()
    }
}

#[repr(C)]
pub struct Error {
    domain: u32,
    code: i32,
    message: Option<NonNull<c_char>>,
}

impl Foreign for Error {
    fn release(api: &Api) -> Release {
        api.g_error_free
    }
}

impl Error {
    pub fn message(&self) -> String {
        self.message.map(|m| Text(m, PhantomData).copy()).unwrap_or_default()
    }
}

/// All plugins that are known, which stays for as long as the process.
#[repr(C)]
pub struct Registry([u8; 0]);

/// A list that owns what is in it, until that is taken out.
#[repr(C)]
pub struct List<T: Foreign = Device> {
    data: Cell<Option<Owned<T>>>,
    next: Option<NonNull<Self>>,
    prev: Option<NonNull<Self>>,
}

impl<T: Foreign> Foreign for List<T> {
    fn release(api: &Api) -> Release {
        api.g_list_free
    }
}

impl<T: Foreign> Owned<List<T>> {
    pub fn take(self) -> Vec<Owned<T>> {
        let mut devices = vec![];
        let mut node = Some(&*self);
        while let Some(n) = node {
            devices.extend(n.data.take());
            // SAFETY: the list's nodes live until it is dropped.
            node = n.next.map(|next| unsafe { next.as_ref() });
        }
        devices
    }
}

impl Structure {
    pub fn text(&self, api: &Api, key: &CStr) -> Option<String> {
        // SAFETY: the string is the structure's, which nobody changes while it is copied.
        let text = unsafe { (api.gst_structure_get_string)(NonNull::from(self), key.into()) }?;
        Some(Text(text, PhantomData).copy())
    }
}

impl Buffer {
    /// How many bytes there were for `to`.
    pub fn read(&self, api: &Api, to: &mut [u8]) -> usize {
        // SAFETY: it writes at most the given length.
        unsafe { (api.gst_buffer_extract)(self, 0, to.as_mut_ptr().cast(), to.len()) }
    }

    pub fn fill(&self, api: &Api, from: &[i16]) -> usize {
        // SAFETY: it reads at most the given length.
        unsafe { (api.gst_buffer_fill)(self, 0, from.as_ptr().cast(), size_of_val(from)) }
    }
}

/// A GValue, which knows its type.
#[repr(C)]
pub struct Value {
    kind: usize,
    data: [u64; 2],
}

const STRING: usize = 16;

impl Value {
    fn new(api: &Api, fundamental: usize) -> Self {
        let mut value = Self { kind: 0, data: [0; 2] };
        (api.g_value_init)(&mut value, fundamental << 2);
        value
    }
}

impl Drop for Value {
    fn drop(&mut self) {
        if let Ok(api) = api() {
            (api.g_value_unset)(self);
        }
    }
}

pub enum Property<'a> {
    Bool(bool),
    Int(i32),
    Uint(u32),
    Double(f64),
    Text(Option<&'a CStr>),
    Element(&'a Element),
}

impl Element {
    pub fn set(&self, api: &Api, name: &CStr, property: Property) {
        let fundamental = match property {
            Property::Bool(_) => 5,
            Property::Int(_) => 6,
            Property::Uint(_) => 7,
            Property::Double(_) => 15,
            Property::Text(_) => STRING,
            Property::Element(_) => 20,
        };
        let mut value = Value::new(api, fundamental);
        match property {
            Property::Bool(b) => (api.g_value_set_boolean)(&mut value, b.into()),
            Property::Int(i) => (api.g_value_set_int)(&mut value, i),
            Property::Uint(u) => (api.g_value_set_uint)(&mut value, u),
            Property::Double(d) => (api.g_value_set_double)(&mut value, d),
            Property::Text(t) => (api.g_value_set_string)(&mut value, t.map(Text::from)),
            Property::Element(e) => (api.g_value_set_object)(&mut value, Some(e)),
        }
        (api.g_object_set_property)(self, name.into(), &value);
    }

    pub fn int(&self, api: &Api, name: &CStr) -> i32 {
        let mut value = Value::new(api, 6);
        (api.g_object_get_property)(self, name.into(), &mut value);
        (api.g_value_get_int)(&value)
    }
}

/// Makes what a decoder in hardware does.
#[cfg(test)]
pub mod testing {
    use std::os::fd::IntoRawFd;

    use super::*;

    foreign! { Allocator gst_object_unref }

    api! {
        Making "libgstvideo-1.0.so.0" safe {
            gst_buffer_new() -> Option<Owned<Buffer>>;
            gst_buffer_append_memory(&Buffer, Owned<Memory>);
            gst_buffer_add_video_meta_full(&Buffer, u32, i32, u32, u32, u32, &[usize; 4], &[i32; 4]) -> Option<NonNull<VideoMeta>>;
            gst_query_new_allocation(&Caps, i32) -> Option<Owned<Query>>;
            gst_query_find_allocation_meta(&Query, usize, Option<&mut u32>) -> i32;
            gst_bin_add(&Element, &Element) -> i32;
            gst_pad_query(&Element, &Query) -> i32;
            gst_sample_new(&Buffer, &Caps, Option<&c_void>, Option<&c_void>) -> Option<Owned<Sample>>;
        } unsafe {}
    }
    api! {
        Allocating "libgstallocators-1.0.so.0" safe {
            gst_dmabuf_allocator_new() -> Option<Owned<Allocator>>;
            gst_dmabuf_allocator_alloc(&Allocator, i32, usize) -> Option<Owned<Memory>>;
        } unsafe {}
    }

    const NV12: i32 = 23;

    pub fn buffer_of(file: OwnedFd, bytes: usize, size: (u32, u32), at: [usize; 2], stride: [i32; 2]) -> Owned<Buffer> {
        let (making, allocating) = (Making::load().unwrap(), Allocating::load().unwrap());
        let allocator = (allocating.gst_dmabuf_allocator_new)().unwrap();
        let memory = (allocating.gst_dmabuf_allocator_alloc)(&allocator, file.into_raw_fd(), bytes).unwrap();
        let buffer = (making.gst_buffer_new)().unwrap();
        (making.gst_buffer_append_memory)(&buffer, memory);
        let (at, stride) = ([at[0], at[1], 0, 0], [stride[0], stride[1], 0, 0]);
        (making.gst_buffer_add_video_meta_full)(&buffer, 0, NV12, size.0, size.1, 2, &at, &stride).unwrap();
        buffer
    }

    /// Whether a sink answers a decoder that asks, and says that it knows of padding.
    pub fn knows_padding(sink: &Element, caps: &Caps) -> bool {
        let (api, making, (video, _)) = (api().unwrap(), Making::load().unwrap(), memory_api().unwrap());
        let query = (making.gst_query_new_allocation)(caps, 1).unwrap();
        let pad = (api.gst_element_get_static_pad)(sink, c"sink".into()).unwrap();
        (making.gst_pad_query)(&pad, &query) != 0
            && (making.gst_query_find_allocation_meta)(&query, (video.gst_video_meta_api_get_type)(), None) != 0
    }

    pub fn add(bin: &Element, part: &Element) {
        assert_ne!((Making::load().unwrap().gst_bin_add)(bin, part), 0);
    }

    pub fn sample_of(buffer: &Buffer, caps: &Caps) -> Owned<Sample> {
        (Making::load().unwrap().gst_sample_new)(buffer, caps, None, None).unwrap()
    }
}
