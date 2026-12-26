//! AVFoundation owns playback, including selection of VideoToolbox decoders.
//! All player and pixel-buffer references remain on their creating worker.
#![allow(unsafe_code)]
#![expect(
    clippy::multiple_unsafe_ops_per_block,
    reason = "each group of messages shares the receiver and its lifetime guarantee"
)]
use super::{
    audio::Clip,
    output::Device,
    session::{Info, Look, Tick},
};
use block2::RcBlock;
use dux_scene::Pixels;
use libloading::Library;
use objc2::{
    Encode, Encoding, RefEncode, msg_send,
    rc::{Allocated, Retained, autoreleasepool},
    runtime::{AnyClass, AnyObject},
};
use objc2_core_foundation::{CFRetained, CGAffineTransform, CGSize};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSNumber, NSString, NSURL};
use std::{
    cell::Cell,
    ffi::{CStr, c_void},
    ops::RangeInclusive,
    ptr::NonNull,
    sync::{OnceLock, mpsc},
    time::Duration,
};

type Object = Retained<AnyObject>;
/// The most rows of itself that a loop is made of, and for how many seconds of playing. Each costs under a kilobyte.
const ROWS: f64 = 4000.;
const LONG: f64 = 36_000.;
#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Time {
    value: i64,
    scale: i32,
    flags: u32,
    epoch: i64,
}
// SAFETY: CMTime has the four fixed-width C fields above. The runtime knows it without a name.
unsafe impl Encode for Time {
    const ENCODING: Encoding =
        Encoding::Struct("?", &[Encoding::LongLong, Encoding::Int, Encoding::UInt, Encoding::LongLong]);
}
// SAFETY: This matches the CMTime pointer used for an optional display time.
unsafe impl RefEncode for Time {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}
impl Time {
    fn ms(self) -> i64 {
        if self.is_known() { self.value.saturating_mul(1000) / i64::from(self.scale) } else { 0 }
    }
    fn is_known(self) -> bool {
        self.scale > 0 && self.flags & 1 != 0
    }
    fn seconds(self) -> f64 {
        self.value as f64 / f64::from(self.scale)
    }
    fn times(self, n: i64) -> Self {
        Self { value: self.value.saturating_mul(n), ..self }
    }
    /// How often `length` fits in, and what is left.
    fn laps(self, length: Self) -> (i64, Self) {
        if !self.is_known() || !length.is_known() || length.value <= 0 {
            return (0, self);
        }
        let (own, other) = (i128::from(self.scale), i128::from(length.scale));
        let (at, length) = (i128::from(self.value.max(0)) * other, i128::from(length.value) * own);
        let left = i64::try_from(at % length / other).unwrap_or(0);
        ((at / length) as i64, Self { value: left, ..self })
    }
}
#[derive(Clone, Copy)]
#[repr(C)]
struct Range {
    start: Time,
    length: Time,
}
// SAFETY: CMTimeRange is these two times, and has no name either.
unsafe impl Encode for Range {
    const ENCODING: Encoding = Encoding::Struct("?", &[Time::ENCODING, Time::ENCODING]);
}
fn load_framework() -> Result<(), String> {
    static AV: OnceLock<Option<Library>> = OnceLock::new();
    let path = "/System/Library/Frameworks/AVFoundation.framework/AVFoundation";
    // SAFETY: Apple's framework at its fixed place. It stays loaded.
    let loaded = AV.get_or_init(|| unsafe { Library::new(path) }.ok());
    loaded.as_ref().map(|_| ()).ok_or_else(|| "AVFoundation unavailable".into())
}
fn class(name: &CStr) -> Result<&'static AnyClass, String> {
    load_framework()?;
    AnyClass::get(name).ok_or_else(|| format!("Missing class {}", name.to_string_lossy()))
}
const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
/// Brightness and colour in two planes, as decoders write it: three eighths of the memory.
const NV12: u32 = u32::from_be_bytes(*b"420v");
/// Whether pictures may come in planes, for a `VideoSurface`.
#[derive(Default)]
pub struct Takes(bool);
impl Takes {
    pub fn of(_: &dyn dux_scene::VideoSurface) -> Self {
        Self(true)
    }
}
/// A decoded picture. Its memory goes back to the decoder once nothing holds it any more.
#[derive(Clone)]
pub struct Picture(CFRetained<CVPixelBuffer>);
// SAFETY: CoreVideo counts references atomically, and nobody writes to a picture that was given out.
unsafe impl Send for Picture {}
/// There is one kind that a surface may refuse.
pub struct Refused;
impl Picture {
    pub fn refused(&self) -> Refused {
        Refused
    }
    pub fn size(&self) -> (u32, u32) {
        (CVPixelBufferGetWidth(&self.0) as u32, CVPixelBufferGetHeight(&self.0) as u32)
    }
    /// What a `VideoSurface` takes on macOS.
    pub fn native(&self) -> Box<dyn std::any::Any> {
        Box::new(self.0.clone())
    }
    pub fn pixels(&self) -> Option<Pixels> {
        let (p, read) = (&*self.0, CVPixelBufferLockFlags::ReadOnly);
        // SAFETY: a live buffer, unlocked below with the same flags.
        if CVPixelBufferGetPixelFormatType(p) != BGRA || unsafe { CVPixelBufferLockBaseAddress(p, read) } != 0 {
            return None;
        }
        let (w, h) = (CVPixelBufferGetWidth(p), CVPixelBufferGetHeight(p));
        let (stride, base) = (CVPixelBufferGetBytesPerRow(p), CVPixelBufferGetBaseAddress(p).cast::<u8>());
        let mut pixels = None;
        if !base.is_null() && w > 0 && h > 0 && w.saturating_mul(h) <= 8192 * 4320 && stride >= 4 * w {
            let mut rgba = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                // SAFETY: the lock guarantees stride bytes for each packed BGRA row.
                rgba.extend_from_slice(unsafe { std::slice::from_raw_parts(base.add(y * stride), 4 * w) });
            }
            for px in rgba.as_chunks_mut::<4>().0 {
                px.swap(0, 2)
            }
            pixels = Some(Pixels { width: w as u32, height: h as u32, rgba: rgba.into() });
        }
        // SAFETY: locked above.
        unsafe { CVPixelBufferUnlockBaseAddress(p, read) };
        pixels
    }
}
fn frame(output: &AnyObject, time: Time) -> Option<(Picture, Time)> {
    let mut at = time;
    // SAFETY: output is the retained AVPlayerItemVideoOutput below. A
    // successful copy transfers one reference, which the picture takes.
    let buffer = unsafe {
        let ready: bool = msg_send![output,hasNewPixelBufferForItemTime:time];
        if !ready {
            return None;
        }
        let p: *mut CVPixelBuffer = msg_send![output,copyPixelBufferForItemTime:time,itemTimeForDisplay:&raw mut at];
        CFRetained::from_raw(NonNull::new(p)?)
    };
    Some((Picture(buffer), at))
}

/// Waits until the asset knows these. An item would only do so while the main thread serves its queue.
fn load(asset: &AnyObject, keys: &[&str]) -> Result<(), String> {
    let names: Vec<_> = keys.iter().map(|k| NSString::from_str(k)).collect();
    let (done, loaded) = mpsc::channel();
    let tell = RcBlock::new(move || _ = done.send(()));
    // SAFETY: asset is an AVURLAsset. It copies the block, which owns all that it uses and may run on any thread.
    unsafe {
        let names = NSArray::from_retained_slice(&names);
        let _: () = msg_send![asset,loadValuesAsynchronouslyForKeys:&*names,completionHandler:&*tell];
    }
    loaded.recv_timeout(Duration::from_secs(8)).map_err(|_| "Timed out opening media")?;
    for name in &names {
        let mut error: Option<Retained<NSError>> = None;
        // SAFETY: as above, with room for an error that is given retained.
        let status: isize = unsafe { msg_send![asset,statusOfValueForKey:&**name,error:&mut error] };
        if status != 2 {
            return Err(told(error));
        }
    }
    Ok(())
}
/// How long the asset's pictures stay, by its first track of them.
fn picture(asset: &AnyObject) -> Duration {
    // SAFETY: the tracks of this AVURLAsset are loaded. Each has a rate, 0 if it isn't known.
    let rate: f32 = unsafe {
        let all: Retained<NSArray> = msg_send![asset,tracksWithMediaType:&*NSString::from_str("vide")];
        all.firstObject().map_or(0., |t| msg_send![&*t, nominalFrameRate])
    };
    if rate > 0. { Duration::from_secs_f32(1. / rate) } else { Duration::ZERO }
}
/// The size at which the first track's pictures are shown, before they are turned, and how they are turned.
fn look(asset: &AnyObject) -> ((u32, u32), Look) {
    // SAFETY: as above. Both are known once the tracks are loaded.
    let (size, t): (CGSize, CGAffineTransform) = unsafe {
        let all: Retained<NSArray> = msg_send![asset,tracksWithMediaType:&*NSString::from_str("vide")];
        let Some(track) = all.firstObject() else { return Default::default() };
        (msg_send![&*track, naturalSize], msg_send![&*track, preferredTransform])
    };
    // Turned, then mirrored: that turns the sign of what x becomes.
    let mirrored = t.a * t.d - t.b * t.c < 0.;
    let quarters = (t.b.atan2(if mirrored { -t.a } else { t.a }) / std::f64::consts::FRAC_PI_2).round() as i32;
    let look = Look { angle: quarters.rem_euclid(4) * 90, mirrored, ..Default::default() };
    ((size.width.round() as u32, size.height.round() as u32), look)
}
/// Width to height of the pixels of a picture of `size` that is to be shown at `natural`.
fn pixel(natural: (u32, u32), size: (u32, u32)) -> (u32, u32) {
    let (x, y) = (natural.0.saturating_mul(size.1), natural.1.saturating_mul(size.0));
    if x == 0 || y == 0 { (1, 1) } else { (x, y) }
}
/// What an item puts its pictures in, with memory that the GPU can draw from.
fn output(format: u32) -> Result<Object, String> {
    let class = class(c"AVPlayerItemVideoOutput")?;
    let keys = ["PixelFormatType", "IOSurfaceProperties", "MetalCompatibility"].map(NSString::from_str);
    let (format, metal) = (NSNumber::numberWithUnsignedInt(format), NSNumber::numberWithBool(true));
    let empty = NSDictionary::<NSString, NSNumber>::new();
    let values: [&AnyObject; 3] = [&format, &empty, &metal];
    let attrs = NSDictionary::<NSString, AnyObject>::from_slices(&keys.each_ref().map(|k| &**k), &values);
    // SAFETY: the class takes a dictionary of CoreVideo's keys, which it copies.
    Ok(unsafe {
        let alloc: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![alloc,initWithPixelBufferAttributes:&*attrs]
    })
}
/// The milliseconds, rounded down as positions are, that a picture shown from `at` seconds on is for.
fn times(at: f64, picture: Duration) -> RangeInclusive<i64> {
    let from = (at * 1000. + 0.01) as i64;
    from..=from.max(((at + picture.as_secs_f64()) * 1000. - 0.01).ceil() as i64 - 1)
}
/// The asset `rows` times in a row, which plays without a gap. None if the system can't, as with a live stream.
fn row(asset: &AnyObject, length: Time, rows: i64) -> Option<Object> {
    let class = class(c"AVMutableComposition").ok()?;
    let range = Range { start: Time { value: 0, epoch: 0, ..length }, length };
    // SAFETY: the asset's duration and tracks are loaded. No error is asked for.
    unsafe {
        let all: Object = msg_send![class, composition];
        for i in 0..rows {
            let none = std::ptr::null_mut::<*mut NSError>();
            let done: bool = msg_send![&*all,insertTimeRange:range,ofAsset:asset,atTime:length.times(i),error:none];
            if !done {
                return None;
            }
        }
        Some(all)
    }
}
fn told(error: Option<Retained<NSError>>) -> String {
    error.map_or_else(|| "Cannot open media".into(), |e| e.localizedDescription().to_string())
}

pub struct Stream {
    pub info: Info,
    player: Object,
    item: Option<Object>,
    output: Option<Object>,
    /// The output gives planes.
    planes: bool,
    rate: f32,
    natural: ((u32, u32), Look),
    looped: Loop,
    /// The tracks that were chosen, for an item that has none yet or takes the place of this one.
    chosen: Cell<[Option<i32>; 3]>,
    ready: bool,
    /// The time that was sought, until its picture came.
    sought: Option<i64>,
    /// The last picture and the times it is for, in milliseconds, as the output gives each only once.
    kept: Option<(RangeInclusive<i64>, Picture)>,
}
/// What an item plays that goes on from its start.
#[derive(Default)]
struct Loop {
    asset: Option<Object>,
    length: Time,
    /// How often to start again, -1 for ever.
    more: i64,
    /// How often the item has the asset in a row, and after how many of them it was told to stop.
    rows: i64,
    stop: i64,
    /// The row that plays, and whether it stopped after it.
    row: i64,
    ended: bool,
    /// Where a seek goes. Until it is there, what plays is from before, or from after the end.
    going: Option<Time>,
}
impl Loop {
    /// How many rows it plays, from the first one.
    fn last(&self) -> i64 {
        if self.more < 0 { self.stop } else { self.row.saturating_add(self.more + 1).min(self.stop) }
    }
    /// Whether the last seek isn't there yet, as far as the time tells.
    fn goes(&mut self, now: Time) -> bool {
        let far = |to: Time| !(-0.05..self.length.seconds()).contains(&(now.seconds() - to.seconds()));
        self.going = self.going.filter(|to| self.length.is_known() && self.length.value > 0 && far(*to));
        self.going.is_some()
    }
    /// `ms` in the row that plays, as the time goes on from row to row.
    fn at(&self, ms: i64) -> Time {
        let (whole, plain) = (self.length.times(self.row), Time { value: ms, scale: 1000, flags: 1, epoch: 0 });
        match self.length.scale.checked_mul(1000) {
            _ if self.rows == 1 => plain,
            // The end is the start of the next row.
            Some(scale) => {
                let ms = ms.min(self.length.ms() - 1).max(0);
                Time { value: whole.value * 1000 + ms * i64::from(self.length.scale), scale, ..plain }
            }
            None => Time { value: whole.ms() + ms, ..plain },
        }
    }
}
impl Stream {
    pub fn open(url: &str, target: Option<&str>, Takes(planes): Takes) -> Result<Self, String> {
        autoreleasepool(|_| {
            let url = NSURL::URLWithString(&NSString::from_str(url)).ok_or("Invalid media URL")?;
            let player_class = class(c"AVPlayer")?;
            let asset_class = class(c"AVURLAsset")?;
            let item_class = class(c"AVPlayerItem")?;
            // SAFETY: The objects are retained by msg_send. The item owns its
            // output and stays associated with this player until teardown.
            unsafe {
                let asset: Object = msg_send![asset_class,URLAssetWithURL:&*url,options:None::<&NSDictionary>];
                load(&asset, &["playable", "duration", "tracks"])?;
                let playable: bool = msg_send![&*asset, isPlayable];
                if !playable {
                    return Err("The system can't play this kind of media".into());
                }
                let item: Object = msg_send![item_class,playerItemWithAsset:&*asset];
                // The planes of HDR can't be drawn, and to BGRA the system maps its tones.
                let hdr = NSString::from_str("public.contains-hdr-video");
                let hdr: Retained<NSArray> = msg_send![&*asset,tracksWithMediaCharacteristic:&*hdr];
                let planes = planes && hdr.count() == 0;
                let output = output(if planes { NV12 } else { BGRA })?;
                let _: () = msg_send![&*item,addOutput:&*output];
                let player: Object = msg_send![player_class,playerWithPlayerItem:&*item];
                let _: () = msg_send![&*player,setMuted:target.is_none()];
                let duration: Time = msg_send![&*asset, duration];
                let tracks = |kind: &str| {
                    let t: Retained<NSArray> = msg_send![&*asset,tracksWithMediaType:&*NSString::from_str(kind)];
                    t.count() as i32
                };
                let info = Info {
                    duration: duration.ms().max(0),
                    audio: tracks("soun"),
                    video: tracks("vide"),
                    text: tracks("sbtl"),
                    picture: picture(&asset),
                };
                let stream = Self {
                    player,
                    item: Some(item),
                    info,
                    output: Some(output),
                    planes,
                    rate: 1.,
                    natural: look(&asset),
                    looped: Loop { asset: Some(asset), length: duration, rows: 1, stop: 1, ..Default::default() },
                    chosen: Cell::default(),
                    ready: false,
                    sought: None,
                    kept: None,
                };
                if let Some(device) = target {
                    stream.device(device)
                }
                Ok(stream)
            }
        })
    }
    pub fn clip(clip: &Clip, target: &str) -> Result<Self, String> {
        // AVAudioPlayer needs a container around the interleaved PCM.
        let bytes = (clip.samples.len() * 2) as u32;
        let width = (clip.channels * 2) as u16;
        let mut wav = Vec::with_capacity(bytes as usize + 44);
        wav.extend(b"RIFF");
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0");
        wav.extend((clip.channels as u16).to_le_bytes());
        wav.extend(clip.rate.to_le_bytes());
        wav.extend(clip.rate.saturating_mul(width.into()).to_le_bytes());
        wav.extend(width.to_le_bytes());
        wav.extend(b"\x10\0data");
        wav.extend(bytes.to_le_bytes());
        for v in &clip.samples {
            wav.extend(v.to_le_bytes())
        }
        let class = class(c"AVAudioPlayer")?;
        autoreleasepool(|_| {
            let data = NSData::with_bytes(&wav);
            // SAFETY: initWithData:error: retains the data, and accepts a
            // null optional error out-parameter. Check the nullable result.
            let player: Option<Object> = unsafe {
                let alloc: Allocated<AnyObject> = msg_send![class, alloc];
                msg_send![alloc,initWithData:&*data,error:std::ptr::null_mut::<*mut NSError>()]
            };
            let stream = Self {
                info: Info { audio: 1, duration: clip.duration(), ..Default::default() },
                player: player.ok_or("Invalid PCM")?,
                item: None,
                output: None,
                planes: false,
                rate: 1.,
                natural: Default::default(),
                looped: Loop::default(),
                chosen: Cell::default(),
                ready: false,
                sought: None,
                kept: None,
            };
            if !target.is_empty() {
                stream.device(target)
            }
            Ok(stream)
        })
    }
    pub fn play(&mut self, on: bool) -> Result<(), String> {
        // SAFETY: Both player classes have pause. AVAudioPlayer play returns
        // BOOL, whereas AVPlayer takes an explicit float rate.
        unsafe {
            if !on {
                let _: () = msg_send![&*self.player, pause];
            } else if self.item.is_some() {
                let _: () = msg_send![&*self.player,setRate:self.rate];
            } else {
                let ok: bool = msg_send![&*self.player, play];
                if !ok {
                    return Err("Audio output unavailable".into());
                }
            }
        }
        Ok(())
    }
    /// Changes to pictures that can be copied. Tells the position.
    pub fn plain(&mut self, _: Refused, _: Takes) -> Result<i64, String> {
        let Some(item) = self.item.as_ref().filter(|_| self.planes) else { return Ok(0) };
        let new = output(BGRA)?;
        // SAFETY: the item of this player, and an output that it has or gets.
        let time: Time = unsafe {
            if let Some(old) = &self.output {
                let _: () = msg_send![&**item,removeOutput:&**old];
            }
            let _: () = msg_send![&**item,addOutput:&*new];
            msg_send![&*self.player, currentTime]
        };
        (self.output, self.planes, self.kept) = (Some(new), false, None);
        Ok(time.laps(self.looped.length).1.ms())
    }
    pub fn volume(&self, gain: f64) {
        // SAFETY: Both players take a normalized float volume.
        unsafe {
            let _: () = msg_send![&*self.player,setVolume:gain.clamp(0.,1.) as f32];
        }
    }
    pub fn device(&self, uid: &str) {
        let id = (!uid.is_empty()).then(|| NSString::from_str(uid));
        // SAFETY: Both players take an optional CoreAudio UID, none for the default output.
        unsafe {
            if self.item.is_some() {
                let _: () = msg_send![&*self.player,setAudioOutputDeviceUniqueID:id.as_deref()];
            } else {
                let _: () = msg_send![&*self.player,setCurrentDevice:id.as_deref()];
            }
        }
    }
    pub fn seek(&mut self, ms: i64, rate: f64) {
        if self.item.is_none() {
            return;
        }
        (self.rate, self.sought) = (rate as f32, Some(ms));
        // SAFETY: The media player is an AVPlayer, which has a float rate.
        let playing: f32 = unsafe { msg_send![&*self.player, rate] };
        if playing == 0. && !self.looped.ended {
            self.lengthen()
        }
        let l = &mut self.looped;
        if std::mem::take(&mut l.ended) {
            l.row = (l.row + 1) % l.rows
        }
        let t = l.at(ms);
        l.going = Some(t);
        self.until();
        // SAFETY: as above, taking CMTime by value.
        unsafe {
            let exact = Time { value: 0, ..t };
            let _: () = msg_send![&*self.player,seekToTime:t,toleranceBefore:exact,toleranceAfter:exact];
            if playing != 0. {
                let _: () = msg_send![&*self.player,setRate:self.rate];
            }
        }
    }
    pub fn loops(&mut self, more: i32) {
        self.looped.more = more.into();
        if self.item.is_none() {
            return;
        }
        // SAFETY: both are the AVPlayer's, a float and a CMTime.
        let (rate, at): (f32, Time) =
            unsafe { (msg_send![&*self.player, rate], msg_send![&*self.player, currentTime]) };
        // While it plays a change would be seen, even that of the end alone. `tick` stops it early, then, and who hears
        // of an end that comes too early starts it again, a little late.
        if rate == 0. {
            if at.ms() == 0 {
                self.lengthen()
            }
            self.until()
        }
    }
    /// Has an item that can go on, if it is to. The new one is at its start.
    fn lengthen(&mut self) {
        let l = &self.looped;
        let (Some(asset), Some(_), true) = (&l.asset, &self.item, l.more != 0 && l.rows == 1) else { return };
        let seconds = l.length.seconds();
        if !(l.length.is_known() && seconds > 0.) {
            return;
        }
        // It may be told later to go on more often than now.
        let rows = (LONG / seconds).clamp(2., ROWS) as i64;
        let Some(all) = autoreleasepool(|_| row(asset, l.length, rows)) else { return };
        autoreleasepool(|_| {
            let Ok(class) = class(c"AVPlayerItem") else { return };
            let Ok(new) = output(if self.planes { NV12 } else { BGRA }) else { return };
            // SAFETY: a new item for this player, with an output of its own.
            let item: Object = unsafe {
                let item: Object = msg_send![class,playerItemWithAsset:&*all];
                let _: () = msg_send![&*item,addOutput:&*new];
                let _: () = msg_send![&*self.player,replaceCurrentItemWithPlayerItem:&*item];
                item
            };
            (self.item, self.output, self.kept, self.ready) = (Some(item), Some(new), None, false);
            (self.looped.rows, self.looped.row, self.looped.ended) = (rows, 0, false)
        })
    }
    /// Has it stop after as many rows as are still to come.
    fn until(&mut self) {
        let l = &mut self.looped;
        let before = std::mem::replace(&mut l.stop, l.rows);
        l.stop = l.last();
        // Even the same again makes it start anew.
        if l.stop == before {
            return;
        }
        let Some(item) = self.item.as_ref().filter(|_| l.rows > 1) else { return };
        // SAFETY: the item takes a CMTime, at any time.
        unsafe {
            let _: () = msg_send![&**item,setForwardPlaybackEndTime:l.length.times(l.stop)];
        }
    }
    pub fn track(&self, k: usize, index: i32) {
        let mut chosen = self.chosen.get();
        chosen[k] = Some(index);
        self.chosen.set(chosen);
        self.choose()
    }
    fn choose(&self) {
        for (k, index) in self.chosen.get().into_iter().enumerate() {
            if let Some(index) = index {
                self.enable(k, index)
            }
        }
    }
    fn enable(&self, k: usize, index: i32) {
        let Some(item) = &self.item else { return };
        // SAFETY: AVPlayerItem.tracks holds AVPlayerItemTrack objects, each
        // with an optional AVAssetTrack carrying the media type.
        unsafe {
            let tracks: Retained<NSArray> = msg_send![&**item, tracks];
            let mut n = 0;
            for i in 0..tracks.count() {
                let t = tracks.objectAtIndex(i);
                let asset: Option<Object> = msg_send![&*t, assetTrack];
                if let Some(asset) = asset {
                    let kind: Retained<NSString> = msg_send![&*asset, mediaType];
                    if kind.to_string() == ["soun", "vide", "sbtl"][k] {
                        let _: () = msg_send![&*t,setEnabled:n==index];
                        n += 1
                    }
                }
            }
        }
    }
    /// The picture at the time that was sought, which may be the one that was already given for it.
    fn at(&mut self, ms: i64, position: i64, new: Option<Picture>) -> Option<Picture> {
        if let Some(p) = new {
            if (position - ms).abs() <= 50 {
                self.sought = None;
                // It's what the player has for that time, whatever its own time says.
                if let Some((times, _)) = self.kept.as_mut().filter(|(times, _)| !times.contains(&ms)) {
                    *times = ms..=ms
                }
            }
            return Some(p);
        }
        let kept = self.kept.as_ref().filter(|(times, _)| times.contains(&ms)).map(|(_, p)| p.clone());
        if kept.is_some() {
            self.sought = None
        }
        kept
    }
    pub fn tick(&mut self) -> Result<Tick, String> {
        // SAFETY: currentTime returns CMTime on AVPlayer and seconds on
        // AVAudioPlayer. The optional item distinguishes those two receivers.
        autoreleasepool(|_| unsafe {
            if let Some(item) = &self.item {
                let status: isize = msg_send![&**item, status];
                if status == 2 {
                    return Err(told(msg_send![&**item, error]));
                }
                if status == 1 && !std::mem::replace(&mut self.ready, true) {
                    self.choose()
                }
                let t: Time = msg_send![&*self.player, currentTime];
                let l = &mut self.looped;
                // A stream may be a little longer than it said.
                let (row, left) = if l.rows > 1 { t.laps(l.length) } else { (0, t) };
                // It ends where the next row would start.
                let over = row >= l.last();
                let position = if over { self.info.duration } else { left.ms().max(0) };
                // Its time may still be the one before a seek.
                let again = row == l.row + 1 && !over;
                if again {
                    l.row = row;
                    l.more -= i64::from(l.more > 0)
                }
                let goes = l.goes(t);
                let position = self.sought.filter(|_| goes).unwrap_or(position);
                // What comes after the end is not to be seen.
                let (pixels, at) = self.output.as_ref().filter(|_| !goes && !over).and_then(|v| frame(v, t)).unzip();
                if let (Some(p), Some(at)) = (&pixels, at) {
                    self.kept = Some((times(at.laps(self.looped.length).1.seconds(), self.info.picture), p.clone()))
                }
                let late = at.map_or(0., |at| t.seconds() - at.seconds());
                // It stops by itself, at a time that may be a little short. The time of a seek to the start comes late,
                // but its rate doesn't.
                let rate: f32 = msg_send![&*self.player, rate];
                let mut end = self.info.duration > 0 && rate == 0. && position + 100 >= self.info.duration;
                if over && !goes && rate != 0. && left.ms() > 0 {
                    // It was told only while it played that this is the end.
                    let _: () = msg_send![&*self.player, pause];
                    end = true
                }
                self.looped.ended = end;
                let pixels = match self.sought.filter(|_| rate == 0.) {
                    Some(ms) => self.at(ms, position, pixels),
                    None => pixels,
                };
                let (natural, mut look) = self.natural;
                if let Some(p) = &pixels {
                    look.pixel = pixel(natural, p.size())
                }
                Ok(Tick { position, pixels, look, again: again.into(), end, late })
            } else {
                let seconds: f64 = msg_send![&*self.player, currentTime];
                let on: bool = msg_send![&*self.player, isPlaying];
                Ok(Tick { position: (seconds * 1000.) as i64, end: !on, ..Default::default() })
            }
        })
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.play(false);
    }
}

/// The devices, and whether their changes will be told.
pub fn devices() -> (Vec<Device>, bool) {
    let mut list = outputs();
    if let Ok(c) = class(c"AVCaptureDevice") {
        // SAFETY: Listing device descriptions opens no capture session.
        autoreleasepool(|_| unsafe {
            for (mode, kind) in [(1, "soun"), (3, "vide")] {
                let devices: Retained<NSArray> = msg_send![c,devicesWithMediaType:&*NSString::from_str(kind)];
                for i in 0..devices.count() {
                    let d = devices.objectAtIndex(i);
                    let name: Retained<NSString> = msg_send![&*d, localizedName];
                    let id: Retained<NSString> = msg_send![&*d, uniqueID];
                    list.push(Device { mode, id: id.to_string(), name: name.to_string() })
                }
            }
        })
    }
    (list, false)
}
pub fn when_devices_change(_: impl FnOnce() + Send + 'static) -> u64 {
    0
}
pub fn forget(_: u64) {}
pub fn warm_up<T>(_: impl FnOnce() -> (Takes, T)) {}
#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}
fn outputs() -> Vec<Device> {
    type Size = unsafe extern "C" fn(u32, *const Address, u32, *const c_void, *mut u32) -> i32;
    type Read = unsafe extern "C" fn(u32, *const Address, u32, *const c_void, *mut u32, *mut c_void) -> i32;
    let addr = |key, scope| Address { selector: u32::from_be_bytes(key), scope: u32::from_be_bytes(scope), element: 0 };
    // SAFETY: CoreAudio property reads are bounded by the byte length passed
    // in. UID and name return owned CFStrings, toll-free bridged to NSString.
    unsafe {
        let Ok(lib) = Library::new("/System/Library/Frameworks/CoreAudio.framework/CoreAudio") else { return vec![] };
        let (Ok(size), Ok(read)) =
            (lib.get::<Size>(b"AudioObjectGetPropertyDataSize"), lib.get::<Read>(b"AudioObjectGetPropertyData"))
        else {
            return vec![];
        };
        let len = |id, key: &Address| {
            let mut n = 0u32;
            if size(id, key, 0, std::ptr::null(), &mut n) == 0 { n } else { 0 }
        };
        let null = std::ptr::null();
        let devices = addr(*b"dev#", *b"glob");
        let mut bytes = len(1, &devices);
        if bytes == 0 || bytes % 4 != 0 {
            return vec![];
        }
        let mut ids = vec![0u32; (bytes / 4) as usize];
        if read(1, &devices, 0, null, &mut bytes, ids.as_mut_ptr().cast()) != 0 {
            return vec![];
        }
        let mut default = 0u32;
        let mut n = 4;
        read(1, &addr(*b"dOut", *b"glob"), 0, null, &mut n, (&raw mut default).cast());
        ids.truncate((bytes / 4) as usize);
        ids.sort_by_key(|&id| id != default);
        ids.into_iter()
            .filter(|&id| len(id, &addr(*b"stm#", *b"outp")) > 0)
            .filter_map(|id| {
                let string = |key| {
                    let mut ptr = std::ptr::null_mut::<NSString>();
                    let mut n = std::mem::size_of_val(&ptr) as u32;
                    if read(id, &addr(key, *b"glob"), 0, null, &mut n, (&raw mut ptr).cast()) != 0 {
                        return None;
                    }
                    Retained::from_raw(ptr).map(|s| s.to_string())
                };
                Some(Device { mode: 2, id: string(*b"uid ")?, name: string(*b"lnam")? })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    #[test]
    fn times_of_a_picture() {
        let of = |at, rate: f64| times(at, Duration::from_secs_f64(1. / rate));
        assert_eq!(of(0., 25.), 0..=39);
        assert_eq!(of(0.04, 25.), 40..=79);
        assert_eq!(of(0., 29.97), 0..=33);
        assert_eq!(times(0.5, Duration::ZERO), 500..=500);
    }
    #[test]
    fn rows_of_a_loop() {
        let time = |value, scale| Time { value, scale, flags: 1, epoch: 0 };
        let laps = |t: Time, length| {
            let (n, left) = t.laps(length);
            (n, left.ms())
        };
        assert_eq!(laps(time(1999, 1000), time(25_600, 12_800)), (0, 1999));
        assert_eq!(laps(time(6_000_000_000, 1_000_000_000), time(25_600, 12_800)), (3, 0));
        assert_eq!(laps(time(500, 1000), time(0, 1000)), (0, 500));
        assert_eq!(laps(time(500, 1000), Time::default()), (0, 500));
        let mut l = Loop { length: time(1001, 600), rows: 1, stop: 1, ..Default::default() };
        assert_eq!((l.last(), l.at(9000).ms()), (1, 9000));
        (l.rows, l.stop, l.more, l.row) = (10, 10, 2, 3);
        assert_eq!((l.last(), l.at(40).ms(), l.at(9000).laps(l.length).0), (6, 5045, 3));
        l.more = -1;
        assert_eq!(l.last(), 10);
        (l.more, l.row) = (20, 9);
        assert_eq!(l.last(), 10);
        // At the end of row 2, on the way into the next one.
        l.row = 3;
        l.going = Some(l.at(300));
        assert!(l.goes(l.at(0)) && l.goes(l.at(200)) && !l.goes(l.at(300)) && !l.goes(l.at(0)));
    }

    /// Plays to the end. The pictures, the starts from the start, how many milliseconds it took, and the longest that a
    /// picture stayed after the first ones.
    fn plays(s: &mut Stream) -> (u32, u32, u128, u128) {
        s.play(true).unwrap();
        let (mut pictures, mut again, mut longest) = (0, 0, 0);
        let (start, mut first, mut last) = (Instant::now(), None, Instant::now());
        loop {
            let t = s.tick().unwrap();
            if t.pixels.is_some() {
                pictures += 1;
                first.get_or_insert_with(Instant::now);
                if pictures > 3 {
                    longest = longest.max(last.elapsed().as_millis())
                }
                last = Instant::now();
            }
            again += t.again;
            if t.end {
                return (pictures, again, first.unwrap_or(start).elapsed().as_millis(), longest);
            }
            assert!(start.elapsed().as_secs() < 8, "{pictures} pictures, {again} times again");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    /// Five pictures in half a second each time.
    fn loops() {
        for name in ["red.mp4", "wide.mp4"] {
            let url = url::Url::from_file_path(crate::fixture(name)).unwrap();
            let open = || Stream::open(url.as_str(), None, Takes(true)).unwrap();
            let mut s = open();
            s.loops(3);
            let (pictures, again, ms, longest) = plays(&mut s);
            assert_eq!((pictures, again), (20, 3), "{name}");
            assert!((1850..2150).contains(&ms) && longest < 125, "{name}: {ms} ms, {longest} at once");
            // From the middle, and once more only: the end is told as ever.
            s.loops(1);
            s.seek(300, 1.);
            let (pictures, again, ms, _) = plays(&mut s);
            assert!(again == 1 && (6..=8).contains(&pictures) && (550..850).contains(&ms), "{name}: {pictures} {ms}");
            // It was to go on for ever, and then no longer.
            let mut s = open();
            s.loops(-1);
            s.play(true).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            s.loops(0);
            let (pictures, again, ms, _) = plays(&mut s);
            assert!(again == 0 && pictures <= 5 && ms < 1000, "{name}: {pictures} {ms} ms");
            // The other way around: the first end comes, and no other.
            s.loops(0);
            s.seek(0, 1.);
            s.play(true).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            s.loops(-1);
            let (pictures, again, _, longest) = plays(&mut s);
            assert!(again == 0 && (4..=5).contains(&pictures) && longest < 125, "{name}: {pictures} {longest}");
            s.loops(3);
            s.seek(0, 1.);
            assert_eq!(plays(&mut s).1, 3);
            // Told only while it plays, it starts again from who hears of the end, until it stands still.
            let mut s = open();
            s.play(true).unwrap();
            s.loops(2);
            assert_eq!(plays(&mut s).1, 0);
            s.loops(1);
            s.seek(0, 1.);
            assert_eq!(plays(&mut s).1, 0);
            s.loops(1);
            s.seek(0, 1.);
            s.play(true).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            s.play(false).unwrap();
            s.seek(0, 1.);
            let (pictures, again, _, longest) = plays(&mut s);
            assert!(
                (10..=11).contains(&pictures) && again == 1 && longest < 125,
                "{name}: {pictures} {again} {longest}"
            );
        }
        let url = url::Url::from_file_path(crate::fixture("silence.wav")).unwrap();
        let mut s = Stream::open(url.as_str(), None, Takes::default()).unwrap();
        s.loops(2);
        assert_eq!(plays(&mut s).1, 2);
    }
    const ALONE: &str = "DUX_TEST_LOOPS";
    /// AVFoundation plays only while the main thread serves its queue, which the harness keeps for itself. So this runs
    /// before it in a process of its own.
    extern "C" fn alone() {
        if std::env::var_os(ALONE).is_none() {
            return;
        }
        let done = std::thread::spawn(loops);
        while !done.is_finished() {
            // SAFETY: the main thread's own loop, for a moment at a time.
            autoreleasepool(|_| unsafe {
                let own: Object = msg_send![class(c"NSRunLoop").unwrap(), currentRunLoop];
                let until: Object = msg_send![class(c"NSDate").unwrap(),dateWithTimeIntervalSinceNow:0.02_f64];
                let _: () = msg_send![&*own,runUntilDate:&*until];
            });
            std::thread::sleep(Duration::from_millis(1));
        }
        std::process::exit(i32::from(done.join().is_err()))
    }
    // SAFETY: dyld calls what this section points to before `main`.
    #[used]
    #[unsafe(link_section = "__DATA,__mod_init_func")]
    static BEFORE_MAIN: extern "C" fn() = alone;

    #[test]
    #[ignore = "measures time"]
    fn a_loop_has_no_gap_and_loses_nothing() {
        let mut own = std::process::Command::new(std::env::current_exe().unwrap());
        assert!(own.env(ALONE, "1").status().unwrap().success())
    }
}
