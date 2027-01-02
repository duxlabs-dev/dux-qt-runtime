//! Decoders and the process cache. No engine objects cross the worker boundary.
use crate::svg_text;
use dux_scene::{Buffer, Lines, Pixels, Size, Snapshot};
use image::{
    AnimationDecoder, ColorType, DynamicImage, ImageBuffer, ImageDecoder, ImageFormat, ImageReader, Rgba,
    codecs::{gif, png, webp},
    imageops,
    metadata::Orientation,
};
use resvg::{tiny_skia, usvg};
use std::borrow::Cow;
use std::collections::{HashSet, VecDeque};
use std::hash::{BuildHasher as _, RandomState};
use std::io::{Cursor, Read as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub delay: Duration,
    pub(crate) snapshot: Option<Arc<dyn Snapshot>>,
    /// None once they were let go.
    pixels: Mutex<Option<Arc<Pixels>>>,
}
impl Picture {
    fn new(p: Pixels, delay: Duration) -> Self {
        Self { width: p.width, height: p.height, delay, snapshot: None, pixels: Mutex::new(Some(Arc::new(p))) }
    }
}

pub struct Decoded {
    /// Of an animation, only the first unless the request was for every frame.
    pub frames: Vec<Picture>,
    /// How many the file has.
    pub count: usize,
    pub scale: f64,
    /// Whether another scale of the window needs other pixels.
    pub sized: bool,
    /// Of an SVG: its file is small, whatever its size.
    vectors: bool,
    /// What a large still picture or an SVG of [`MUCH`] was decoded from, to do it again. Its file may be deleted or
    /// written over while it shows, which an open descriptor wouldn't survive in every case.
    from: Option<(Request, Buffer, f64)>,
    /// An SVG with outlines for its text, which another thread may not get again.
    outlined: Option<Buffer>,
}

/// Smaller ones stay in the cache for the next popup that shows them. Decoding this much takes 5 ms and more.
const LARGE: usize = 4 << 20;
/// SVGs from here on go once nothing shows them any more: their file is small, and drawing one takes a few milliseconds.
const MUCH: usize = 1 << 20;

impl Decoded {
    /// Whether its texture is worth freeing soon.
    pub fn is_large(&self) -> bool {
        self.frames.iter().map(|f| f.width as usize * f.height as usize * 4).sum::<usize>() >= LARGE
    }

    pub fn bytes(&self) -> usize {
        self.frames
            .iter()
            .map(|f| {
                if let Some(snapshot) = &f.snapshot {
                    return snapshot.bytes();
                }
                f.pixels.lock().unwrap().as_ref().map_or(0, |p| p.rgba.len())
            })
            .sum()
    }
    /// With what it can be decoded from again.
    fn held(&self) -> usize {
        self.bytes() + self.from.as_ref().map_or(0, |(_, file, _)| file.len())
    }
    fn is_gone(&self) -> bool {
        self.frames.iter().any(|f| f.snapshot.is_none() && f.pixels.lock().unwrap().is_none())
    }
    /// Whether [`Self::let_go`] would.
    pub fn lets_go(&self) -> bool {
        self.from.is_some() && self.is_large()
    }
    /// Which of `frames` to show for a `currentFrame`. An `Image` stays at the first, as in Qt.
    pub fn shown(&self, frame: usize) -> usize {
        frame.min(self.frames.len().saturating_sub(1))
    }
    fn is_drawing(&self) -> bool {
        self.vectors && self.from.is_some() && !self.is_gone()
    }
    /// Drops the pixels of a large picture, which are decoded again when something asks for them.
    pub fn let_go(&self) -> bool {
        let goes = self.lets_go();
        if goes {
            self.frames[0].pixels.lock().unwrap().take();
        }
        goes
    }
    pub fn pixels(&self, index: usize) -> Option<Arc<Pixels>> {
        let f = self.frames.get(index)?;
        if let Some(snapshot) = &f.snapshot {
            return snapshot.clone().pixels();
        }
        let mut held = f.pixels.lock().unwrap();
        if held.is_none() {
            let (r, bytes, scale) = self.from.as_ref()?;
            *held = decode(r, bytes, *scale).ok()?.frames.pop()?.pixels.into_inner().ok()?;
        }
        held.clone()
    }
    /// The first frame, in the format its name ends with.
    pub(crate) fn save(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(snapshot) = self.frames.first().and_then(|f| f.snapshot.as_ref())
            && let Some(bare) = Bare::of(path)
        {
            let mut saved = Err("no pixels".into());
            if snapshot.look(&mut |lines| saved = bare.save(lines, snapshot.size(), path)) {
                return saved;
            }
        }
        let pixels = self.pixels(0).ok_or("no pixels")?;
        save(&pixels, path)
    }
    pub(crate) fn snapshot(snapshot: Arc<dyn Snapshot>) -> Result<Self, String> {
        let (width, height) = snapshot.size();
        check(width, height)?;
        let frame =
            Picture { width, height, delay: Duration::ZERO, snapshot: Some(snapshot), pixels: Mutex::default() };
        Ok(Self { frames: vec![frame], count: 1, scale: 1., sized: false, vectors: false, from: None, outlined: None })
    }
    pub fn still(p: Pixels, scale: f64) -> Result<Self, String> {
        check(p.width, p.height)?;
        if p.rgba.len() != p.width as usize * p.height as usize * 4 {
            return Err("invalid image buffer".into());
        }
        Ok(Self {
            frames: vec![Picture::new(p, Duration::ZERO)],
            count: 1,
            scale,
            sized: false,
            vectors: false,
            from: None,
            outlined: None,
        })
    }
    pub fn sized(p: Pixels, scale: f64) -> Result<Self, String> {
        Ok(Self { sized: true, ..Self::still(p, scale)? })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub url: String,
    pub size: Size,
    pub scale: f64,
    pub auto: bool,
    pub preserve_aspect: bool,
    pub clip: dux_scene::Rect,
    pub provider: u64,
    /// The file's name is given in full, so that none is looked for that only adds what its format is.
    pub in_full: bool,
    /// For an `AnimatedImage`. Everything else shows the first frame only.
    pub every_frame: bool,
}

/// The text of a longer `data:` URL isn't kept with a picture: it can take twenty times its memory.
const LONG: usize = 64 << 10;

fn is_long(url: &str) -> bool {
    url.len() >= LONG && url.starts_with("data:")
}

impl Request {
    /// The same with a stand-in for the text of a long URL.
    fn brief(&self) -> Self {
        Self {
            url: brief(&self.url).into_owned(),
            size: self.size,
            scale: self.scale,
            auto: self.auto,
            preserve_aspect: self.preserve_aspect,
            clip: self.clip,
            provider: self.provider,
            in_full: self.in_full,
            every_frame: self.every_frame,
        }
    }
}

/// How the stand-in for a URL of this length begins.
fn brief_start(length: usize) -> String {
    format!("data:{length}:")
}
/// The hash has a key of this run, so that nobody can make two pictures that have the same.
fn brief(url: &str) -> Cow<'_, str> {
    static KEY: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    if !is_long(url) {
        return url.into();
    }
    format!("{}{:016x}", brief_start(url.len()), KEY.hash_one(url)).into()
}

const LIMIT: usize = 64 << 20;
/// The same budget for one file, one full RGBA canvas or all saved frames.
const IMAGE_BYTES: usize = 256 << 20;
#[derive(Default)]
struct Cache {
    next_provider: u64,
    providers: HashSet<u64>,
    entries: VecDeque<(Request, Arc<Decoded>)>,
}
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

pub struct ProviderId(u64);

impl ProviderId {
    pub fn new() -> Self {
        let mut c = CACHE.lock().unwrap();
        c.next_provider += 1;
        let id = c.next_provider;
        c.providers.insert(id);
        Self(id)
    }

    pub fn number(&self) -> u64 {
        self.0
    }
}

impl Drop for ProviderId {
    fn drop(&mut self) {
        let mut c = CACHE.lock().unwrap();
        c.providers.remove(&self.0);
        c.entries.retain(|(k, _)| k.provider != self.0);
    }
}

pub fn cached(key: &Request) -> Option<Arc<Decoded>> {
    let long;
    let key = if !is_long(&key.url) {
        key
    } else {
        // Hashing megabytes takes a millisecond or more, on the thread of the program.
        let start = brief_start(key.url.len());
        if !CACHE.lock().unwrap().entries.iter().any(|(k, _)| k.url.starts_with(&start)) {
            return None;
        }
        long = key.brief();
        &long
    };
    let mut c = CACHE.lock().unwrap();
    let i = c.entries.iter().position(|(k, _)| k == key)?;
    let entry = c.entries.remove(i)?;
    // The renderer had the only copy, and dropped it with the last item that showed it.
    if Arc::strong_count(&entry.1) == 1 && entry.1.is_gone() {
        return None;
    }
    let result = entry.1.clone();
    c.entries.push_front(entry);
    Some(result)
}
pub fn remember(key: Request, image: Arc<Decoded>) {
    let key = if is_long(&key.url) { key.brief() } else { key };
    let bytes = image.held() + key.url.len();
    if bytes > LIMIT {
        return;
    }
    let mut c = CACHE.lock().unwrap();
    if key.provider != 0 && !c.providers.contains(&key.provider) {
        return;
    }
    if c.entries.iter().any(|(k, _)| k == &key) {
        return;
    }
    // As `cached` does, but for pictures that nobody asks for again: each would keep its file.
    c.entries.retain(|(_, i)| Arc::strong_count(i) > 1 || !i.is_gone());
    let mut used: usize = c.entries.iter().map(|(k, i)| i.held() + k.url.len()).sum();
    while used + bytes > LIMIT {
        let Some((k, i)) = c.entries.pop_back() else { break };
        used -= i.held() + k.url.len();
    }
    c.entries.push_front((key, image));
}
/// For a picture whose URL nobody can ask for again.
pub fn forget(url: &str) {
    let url = brief(url);
    CACHE.lock().unwrap().entries.retain(|(k, _)| k.url != url)
}

/// A resize or a closed window can supersede a large picture before the renderer
/// uploads it. Its pixels would otherwise stay in the cache until eviction.
pub fn forget_drawings() -> usize {
    let mut gone = 0;
    CACHE.lock().unwrap().entries.retain(|(_, i)| {
        // Not an animation: a small one is large in all, and takes long to decode.
        let goes = (i.from.is_some() || i.is_large() && i.frames.len() == 1) && Arc::strong_count(i) == 1;
        gone += if goes { i.bytes() } else { 0 };
        !goes
    });
    gone
}
/// The same for one that a texture may be made of again, if that is all that has it besides the cache.
pub fn forget_drawing(image: &Arc<Decoded>) -> usize {
    if !image.is_drawing() {
        return 0;
    }
    let mut c = CACHE.lock().unwrap();
    let at = c.entries.iter().position(|(_, i)| Arc::ptr_eq(i, image));
    if Arc::strong_count(image) > 1 + usize::from(at.is_some()) {
        return 0;
    }
    // Whoever loads it now has a worker draw it, not the thread that asks for the pixels.
    at.map(|at| c.entries.remove(at));
    let bytes = image.bytes();
    image.frames[0].pixels.lock().unwrap().take();
    bytes
}

pub fn path(url: &str) -> Result<PathBuf, String> {
    match url::Url::parse(url) {
        Ok(u) => local_path(&u).ok_or_else(|| format!("not a local file: {url}")),
        Err(_) => Ok(PathBuf::from(url)),
    }
}
/// `QUrl::toLocalFile()`. Windows has paths without a drive, which are on the current one.
pub fn local_path(url: &url::Url) -> Option<PathBuf> {
    let bare = || {
        let mut on_drive = url.clone();
        on_drive.set_path(&format!("/C:{}", url.path()));
        Some(on_drive.to_file_path().ok()?.strip_prefix("C:").ok()?.to_owned())
    };
    let found = url.to_file_path().ok();
    if cfg!(windows) && url.scheme() == "file" && url.host().is_none() { found.or_else(bare) } else { found }
}
/// The way back from [`local_path`].
pub fn file_url(path: &std::path::Path) -> Option<url::Url> {
    let bare = || {
        let mut url = url::Url::from_file_path(std::path::Path::new("C:").join(path)).ok()?;
        let path = url.path().strip_prefix("/C:")?.to_owned();
        url.set_path(&path);
        Some(url)
    };
    let found = url::Url::from_file_path(path).ok();
    if cfg!(windows) && path.has_root() { found.or_else(bare) } else { found }
}
/// The path that a program gives for a file to write: a name or a `file:` URL.
pub fn target(name: &str) -> Result<PathBuf, String> {
    let drive = cfg!(windows) && name.as_bytes().get(1) == Some(&b':');
    if drive { Ok(PathBuf::from(name)) } else { path(name) }
}
#[test]
fn urls_become_paths() {
    let is = |url: &str, expected: &str| assert_eq!(path(url), Ok(PathBuf::from(expected)), "{url}");
    is("a b.png", "a b.png");
    is("file:///tmp/a%20b%23.png", "/tmp/a b#.png");
    assert!(path("https://example.org/a.png").is_err());
    if cfg!(windows) {
        is("file:///C:/a%20b.png", r"C:\a b.png");
        is(r"file://C:\a\b.png", r"C:\a\b.png");
        is("file://server/share/b.png", r"\\server\share\b.png");
        assert_eq!(target("C:/a%20b.png"), Ok("C:/a%20b.png".into()));
    }
    assert_eq!(target("file:///tmp/a%20b.png"), Ok("/tmp/a b.png".into()));
    let drive = if cfg!(windows) { "/C:" } else { "" };
    for url in ["file:///tmp/a%20b%23.png".to_owned(), format!("file://{drive}/tmp/%25.png")] {
        assert_eq!(file_url(&path(&url).unwrap()).map(String::from), Some(url));
    }
}
/// In the format its name ends with.
pub fn save(p: &Pixels, path: &std::path::Path) -> Result<(), String> {
    let len = p.width as usize * p.height as usize * 4;
    if len == 0 || p.rgba.len() < len {
        return Err("invalid image buffer".into());
    }
    if let Some(bare) = Bare::of(path) {
        let lines = Lines { bytes: &p.rgba, stride: p.width as usize * 4, is_bgra: false };
        return bare.save(lines, (p.width, p.height), path);
    }
    let format = ImageFormat::from_path(path).map_err(|e| e.to_string())?;
    let own = image::RgbaImage::from_raw(p.width, p.height, p.rgba.to_vec()).ok_or("invalid image buffer")?;
    let picture = if format == ImageFormat::Jpeg {
        // What shows through is black, as Qt saves it.
        DynamicImage::ImageRgba8(own).into_rgb8().into()
    } else {
        DynamicImage::ImageRgba8(straight(own))
    };
    picture.save_with_format(path, format).map_err(|e| e.to_string())
}
/// Formats without compression. Programs save whole screens in them while something moves, so these go out as they are
/// read. What shows through is black in them too.
#[derive(Clone, Copy, PartialEq)]
enum Bare {
    Bmp,
    Ppm,
}
impl Bare {
    fn of(path: &std::path::Path) -> Option<Self> {
        let ext = path.extension()?;
        let is = |name: &str| ext.eq_ignore_ascii_case(name);
        if is("ppm") { Some(Self::Ppm) } else { is("bmp").then_some(Self::Bmp) }
    }
    fn save(self, lines: Lines<'_>, size: (u32, u32), path: &std::path::Path) -> Result<(), String> {
        self.write(lines, size, path).map_err(|e| e.to_string())
    }
    fn write(self, lines: Lines<'_>, size: (u32, u32), path: &std::path::Path) -> std::io::Result<()> {
        use std::io::Write;
        let is_ppm = self == Self::Ppm;
        let (width, height) = (size.0 as usize, size.1 as usize);
        let row = if is_ppm { width * 3 } else { (width * 3).next_multiple_of(4) };
        let mut file = std::fs::File::create(path)?;
        if is_ppm {
            write!(file, "P6\n{width} {height}\n255\n")?;
        } else {
            let bytes = (row * height) as u32;
            // 3,780 dots a metre: 96 an inch.
            let fields = [54 + bytes, 0, 54, 40, size.0, size.1, 1 | 24 << 16, 0, bytes, 3780, 3780, 0, 0];
            file.write_all(&[&b"BM"[..], fields.map(u32::to_le_bytes).as_flattened()].concat())?;
        }
        let mut block = vec![0; row * height.min(64)];
        for first in (0..height).step_by(64) {
            let count = (height - first).min(64);
            for (y, to) in (first..first + count).zip(block.chunks_exact_mut(row)) {
                // The last row of a BMP comes first.
                let y = if is_ppm { y } else { height - 1 - y };
                let from = &lines.bytes[y * lines.stride..][..width * 4];
                if is_ppm == lines.is_bgra {
                    pack::<true>(from, to);
                } else {
                    pack::<false>(from, to);
                }
            }
            file.write_all(&block[..count * row])?;
        }
        Ok(())
    }
}
/// Leaves out the fourth byte of each pixel, and with `TURN` exchanges the first with the third. Four at a time, as that
/// makes three whole words.
fn pack<const TURN: bool>(from: &[u8], to: &mut [u8]) {
    let word = |p: [u8; 4]| {
        let v = u32::from_le_bytes(p);
        if TURN { v >> 16 & 0xff | v & 0xff00 | (v & 0xff) << 16 } else { v & 0xff_ffff }
    };
    let (fours, rest) = from.as_chunks::<4>().0.as_chunks::<4>();
    let (wide, narrow) = to.split_at_mut(fours.len() * 12);
    for (from, to) in fours.iter().zip(wide.as_chunks_mut::<12>().0) {
        let [a, b, c, d] = from.map(word);
        let words = [a | b << 24, b >> 8 | c << 16, c >> 16 | d << 8];
        to.copy_from_slice(words.map(u32::to_le_bytes).as_flattened());
    }
    for (from, to) in rest.iter().zip(narrow.as_chunks_mut::<3>().0) {
        to.copy_from_slice(&word(*from).to_le_bytes()[..3]);
    }
}
fn straight(mut img: image::RgbaImage) -> image::RgbaImage {
    for p in img.pixels_mut().filter(|p| !matches!(p[3], 0 | 255)) {
        let a = u32::from(p[3]);
        for c in 0..3 {
            p[c] = ((u32::from(p[c]) * 255 + a / 2) / a).min(255) as u8;
        }
    }
    img
}
pub fn file(r: &Request) -> Result<Decoded, String> {
    if let Some(data) = r.url.strip_prefix("data:") {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let (header, payload) = data.split_once(',').ok_or("missing data URL payload")?;
        // Unlike form data, a literal + in a data URL is part of the content.
        // Borrowed if there is nothing to decode.
        let text = Cow::from(percent_encoding::percent_decode_str(payload));
        if !header.split(';').next_back().is_some_and(|s| s.eq_ignore_ascii_case("base64")) {
            return keeping(r, text.into_owned().into(), 1.);
        }
        let padding = text.iter().rev().take_while(|b| **b == b'=').count();
        let mut bytes = Buffer::zeroed((text.len() / 4 * 3).saturating_sub(padding));
        if STANDARD.decode_slice(&text[..], &mut bytes) != Ok(bytes.len()) {
            // Most likely broken, which this tells in its own words.
            bytes = STANDARD.decode(&text[..]).map_err(|e| e.to_string())?.into();
        }
        drop(text);
        return keeping(r, bytes, 1.);
    }
    let mut name = path(&r.url)?;
    if r.scale > 1.
        && let (Some(stem), Some(ext)) = (name.file_stem(), name.extension())
    {
        let hi = name.with_file_name(format!("{}@2x.{}", stem.to_string_lossy(), ext.to_string_lossy()));
        if hi.is_file() {
            name = hi
        }
    }
    if !r.in_full && name.extension().is_none() && !name.exists() {
        // In the order of their names, as Qt tries them.
        let known = ["bmp", "gif", "ico", "jpeg", "jpg", "png", "svg", "svgz", "webp"];
        if let Some(there) = known.iter().map(|e| name.with_extension(e)).find(|p| p.exists()) {
            name = there
        }
    }
    let factor = if name.file_stem().is_some_and(|s| s.to_string_lossy().ends_with("@2x")) { 2. } else { 1. };
    let bytes = read_limited(&name, IMAGE_BYTES).map_err(|e| match e {
        Unread::Device => UNREADABLE,
        Unread::NotAFile(_) | Unread::Other(_) => UNOPENED,
    })?;
    keeping(r, bytes, factor)
}
/// Why a file isn't read. Qt opens a device, and then finds no picture in it.
#[derive(Debug)]
pub enum Unread {
    Device,
    /// A folder, a pipe or a socket.
    NotAFile(std::io::Error),
    Other(std::io::Error),
}
impl From<std::io::Error> for Unread {
    fn from(e: std::io::Error) -> Self {
        Self::Other(e)
    }
}
impl From<Unread> for std::io::Error {
    fn from(e: Unread) -> Self {
        match e {
            Unread::Device => Self::new(std::io::ErrorKind::InvalidInput, "Is a device"),
            Unread::NotAFile(e) | Unread::Other(e) => e,
        }
    }
}
/// Refuses a pipe, which waits for its writer, and a device, which may have no end.
fn regular(file: &std::fs::Metadata) -> Result<(), Unread> {
    use std::io::{Error, ErrorKind};
    let kind = file.file_type();
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt as _;
        if kind.is_char_device() || kind.is_block_device() {
            return Err(Unread::Device);
        }
    }
    if kind.is_dir() {
        return Err(Unread::NotAFile(Error::new(ErrorKind::IsADirectory, "Is a directory")));
    }
    if kind.is_file() {
        return Ok(());
    }
    Err(Unread::NotAFile(Error::new(ErrorKind::InvalidInput, "Not a regular file")))
}
/// Opens a regular file to read it, and nothing else. Also gives its length, which is 0 for most in `/proc`.
pub fn open(name: &Path) -> Result<(std::fs::File, u64), Unread> {
    // Opening a pipe or a device can already have an effect.
    regular(&std::fs::metadata(name)?)?;
    let mut options = std::fs::File::options();
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt as _;
        // Another file may have taken its place since.
        options.custom_flags((OFlags::NONBLOCK | OFlags::NOCTTY).bits() as i32);
    }
    let file = options.read(true).open(name)?;
    let found = file.metadata()?;
    regular(&found)?;
    Ok((file, found.len()))
}
/// Reads a regular file of at most 256 MiB.
pub fn read(name: &Path) -> std::io::Result<Buffer> {
    Ok(read_limited(name, IMAGE_BYTES)?)
}
fn read_limited(name: &Path, limit: usize) -> Result<Buffer, Unread> {
    let (mut file, length) = open(name)?;
    let too_large = || std::io::Error::new(std::io::ErrorKind::InvalidData, "file exceeds input budget");
    let expected = usize::try_from(length).map_err(|_| too_large())?;
    if expected > limit {
        return Err(too_large().into());
    }
    let mut bytes = Buffer::zeroed(expected);
    let mut at = 0;
    while at < expected {
        match file.read(&mut bytes[at..]) {
            Ok(0) => break,
            Ok(n) => at += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    let mut rest = Vec::new();
    file.take((limit - at) as u64 + 1).read_to_end(&mut rest)?;
    if rest.len() > limit - at {
        return Err(too_large().into());
    }
    if at == expected && rest.is_empty() {
        return Ok(bytes);
    }
    // One that another program is writing, or that doesn't tell its size.
    Ok([&bytes[..at], &rest].concat().into())
}

/// No file, or not one that can be read.
pub const UNOPENED: &str = "Cannot open";
/// Bytes that are no picture.
pub const UNREADABLE: &str = "Unsupported image format";

/// Decodes a picture, and keeps the bytes of a large one in place of its pixels for when those are let go.
pub fn keeping(r: &Request, bytes: Buffer, scale: f64) -> Result<Decoded, String> {
    let mut d = decode(r, &bytes, scale).map_err(|_| UNREADABLE)?;
    // Bytes that are hardly fewer save nothing worth decoding again for.
    let enough = if d.vectors { MUCH } else { LARGE };
    let bytes = d.outlined.take().unwrap_or(bytes);
    if d.frames.len() == 1 && d.bytes() >= enough.max(bytes.len() * 2) {
        d.from = Some((r.brief(), bytes, scale));
    }
    Ok(d)
}

fn check(w: u32, h: u32) -> Result<(), String> {
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > (IMAGE_BYTES / 4) as u64 {
        Err(format!("invalid image size {w}x{h}"))
    } else {
        Ok(())
    }
}
fn dimensions(r: &Request, w: f64, h: f64, scale: f64, svg: bool) -> Result<(u32, u32), String> {
    let (a, b) = (r.size.w * scale, r.size.h * scale);
    let (mut width, mut height) = match (a > 0., b > 0.) {
        (false, false) => (w * scale, h * scale),
        (true, false) => (a, a * h / w),
        (false, true) => (b * w / h, b),
        // The two aspect modes need enough pixels to cover the requested
        // rectangle. Stretch fits raster data inside it before painting.
        (true, true) if r.preserve_aspect || !svg => {
            let (x, y) = (a / w, b / h);
            let factor = if r.preserve_aspect { x.max(y) } else { x.min(y) };
            (w * factor, h * factor)
        }
        (true, true) => (a, b),
    };
    if !svg && !r.preserve_aspect {
        width = width.min(w * scale);
        height = height.min(h * scale);
    }
    let (x, y) = (width.round() as u32, height.round() as u32);
    check(x, y)?;
    Ok((x, y))
}

fn svg(r: &Request, bytes: &[u8]) -> Result<Decoded, String> {
    let file = path(&r.url).ok();
    let (tree, outlined) = parse_svg(bytes, file.as_deref().and_then(Path::parent))?;
    let size = tree.size();
    let (w, h) = dimensions(r, size.width().into(), size.height().into(), r.scale, true)?;
    let drawn = Decoded::sized(clip(r, draw_svg(&tree, w, h)?)?, r.scale)?;
    Ok(Decoded { vectors: true, outlined: outlined.map(|text| text.into_bytes().into()), ..drawn })
}
/// Finds the pictures that an SVG links to, which are files but no SVGs, as in Qt. One that is refused isn't drawn.
fn linked<'a>() -> usvg::ImageHrefStringResolverFn<'a> {
    // The tree keeps all of them.
    let left = Mutex::new(IMAGE_BYTES);
    Box::new(move |name, options| {
        let name = options.get_abs_path(Path::new(name.trim()));
        let mut left = left.lock().unwrap();
        let bytes = read_limited(&name, *left).ok()?;
        *left -= bytes.len();
        let format = image::guess_format(&bytes).ok()?;
        let kind = match format {
            ImageFormat::Png => usvg::ImageKind::PNG,
            ImageFormat::Jpeg => usvg::ImageKind::JPEG,
            ImageFormat::Gif => usvg::ImageKind::GIF,
            ImageFormat::WebP => usvg::ImageKind::WEBP,
            _ => return None,
        };
        let (width, height) = ImageReader::with_format(Cursor::new(&bytes[..]), format).into_dimensions().ok()?;
        check(width, height).ok()?;
        Some(kind(Arc::new(bytes.into_vec())))
    })
}
/// `dir` is where the file is, if it is one.
fn parse_svg(bytes: &[u8], dir: Option<&Path>) -> Result<(usvg::Tree, Option<String>), String> {
    use usvg::roxmltree::{Document, ParsingOptions};
    let mut expanded = Vec::new();
    let data = if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(bytes)
            .take(IMAGE_BYTES as u64 + 1)
            .read_to_end(&mut expanded)
            .map_err(|e| e.to_string())?;
        if expanded.len() > IMAGE_BYTES {
            return Err("SVG exceeds image byte limit".into());
        }
        expanded.as_slice()
    } else {
        bytes
    };
    let text = std::str::from_utf8(data).map_err(|e| e.to_string())?;
    let read = |text| {
        let options = ParsingOptions { allow_dtd: true, ..Default::default() };
        Document::parse_with_options(text, options).map_err(|e| e.to_string())
    };
    let options = usvg::Options {
        resources_dir: dir.map(Path::to_owned),
        image_href_resolver: usvg::ImageHrefResolver { resolve_string: linked(), ..Default::default() },
        ..Default::default()
    };
    let tree = |doc: &_| usvg::Tree::from_xmltree(doc, &options).map_err(|e| e.to_string());
    let doc = read(text)?;
    if text.contains("use") {
        check_uses(&doc)?;
    }
    let Some(outlined) = svg_text::outlined(text, &doc) else { return Ok((tree(&doc)?, None)) };
    let tree = tree(&read(&outlined)?)?;
    Ok((tree, Some(outlined)))
}

// usvg discards circular references. Qt rejects the picture. Walk the
// elements and local use edges once, distinguishing reuse from recursion.
fn check_uses(doc: &usvg::roxmltree::Document<'_>) -> Result<(), String> {
    use std::collections::HashMap;
    let ids: HashMap<_, _> = doc.descendants().filter_map(|n| Some((n.attribute("id")?, n))).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let mut done = HashMap::new();
    let mut stack = vec![(doc.root_element(), false)];
    while let Some((node, leaving)) = stack.pop() {
        if leaving {
            done.insert(node.id(), true);
            continue;
        }
        match done.get(&node.id()) {
            Some(true) => continue,
            Some(false) => return Err("circular SVG use reference".into()),
            None => {}
        }
        done.insert(node.id(), false);
        stack.push((node, true));
        stack.extend(node.children().filter(|n| n.is_element()).map(|n| (n, false)));
        if node.has_tag_name("use")
            && let Some(href) =
                node.attribute("href").or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
            && let Some(target) = href.strip_prefix('#').and_then(|id| ids.get(id))
        {
            stack.push((*target, false));
        }
    }
    Ok(())
}
// Filters allocate their own intermediate pictures, possibly larger than the viewport.
fn layers_fit(group: &usvg::Group, transform: tiny_skia::Transform) -> Result<(), String> {
    if !group.filters().is_empty() {
        let rect = group.abs_layer_bounding_box().transform(transform).ok_or("invalid SVG filter bounds")?;
        check(rect.width().ceil() as u32, rect.height().ceil() as u32)?;
    }
    for node in group.children() {
        if let usvg::Node::Group(child) = node {
            layers_fit(child, transform)?;
        }
        let mut result = Ok(());
        node.subroots(|root| {
            if result.is_ok() {
                result = layers_fit(root, transform);
            }
        });
        result?;
    }
    Ok(())
}
fn draw_svg(tree: &usvg::Tree, w: u32, h: u32) -> Result<Pixels, String> {
    let size = tree.size();
    let transform = tiny_skia::Transform::from_scale(w as f32 / size.width(), h as f32 / size.height());
    if !tree.filters().is_empty() {
        layers_fit(tree.root(), transform)?;
    }
    let mut rgba = Buffer::zeroed(w as usize * h as usize * 4);
    let mut pix = tiny_skia::PixmapMut::from_bytes(&mut rgba, w, h).ok_or("invalid SVG size")?;
    resvg::render(tree, transform, &mut pix);
    Ok(Pixels { width: w, height: h, rgba })
}
/// Draws an icon file as large as fits the size in pixels, with its proportions. Only vectors are enlarged.
/// `dir` is where the file is, if it is one.
pub fn icon(bytes: &[u8], dir: Option<&Path>, width: u32, height: u32) -> Result<Pixels, String> {
    let fit = |w: f64, h: f64, largest: f64| {
        let ratio = (f64::from(width) / w).min(f64::from(height) / h).min(largest);
        let size = |v: f64| ((v * ratio).round() as u32).max(1);
        (size(w), size(h))
    };
    let Ok(format) = image::guess_format(bytes) else {
        let (tree, _) = parse_svg(bytes, dir)?;
        let (w, h) = fit(tree.size().width().into(), tree.size().height().into(), f64::INFINITY);
        check(w, h)?;
        return draw_svg(&tree, w, h);
    };
    let reader = || ImageReader::with_format(Cursor::new(bytes), format);
    let (w, h) = reader().into_dimensions().map_err(err)?;
    check(w, h)?;
    let (w, h) = fit(w.into(), h.into(), 1.);
    let r = Request {
        url: String::new(),
        size: Size { w: w.into(), h: h.into() },
        scale: 1.,
        auto: false,
        preserve_aspect: false,
        clip: Default::default(),
        provider: 0,
        in_full: false,
        every_frame: false,
    };
    raster(&r, still(reader().into_decoder().map_err(err)?, false)?, 1.)
}
/// The part of a picture of this size that is asked for: where it starts and how large it is.
fn part(r: &Request, w: u32, h: u32) -> Result<(usize, usize, u32, u32), String> {
    let c = r.clip.intersect(dux_scene::Rect::new(0., 0., w.into(), h.into()));
    let (width, height) = (c.w as u32, c.h as u32);
    check(width, height)?;
    Ok((c.x as usize, c.y as usize, width, height))
}
fn clip(r: &Request, p: Pixels) -> Result<Pixels, String> {
    if r.clip.is_empty() {
        return Ok(p);
    }
    let (left, top, width, height) = part(r, p.width, p.height)?;
    let row = width as usize * 4;
    let mut rgba = Buffer::zeroed(row * height as usize);
    for (y, to) in rgba.chunks_exact_mut(row).enumerate() {
        let at = ((top + y) * p.width as usize + left) * 4;
        to.copy_from_slice(&p.rgba[at..at + row]);
    }
    Ok(Pixels { width, height, rgba })
}
type Picture8 = ImageBuffer<Rgba<u8>, Buffer>;

/// Decodes into the memory the picture stays in, and spreads its channels there.
fn still(mut d: impl ImageDecoder, turn: bool) -> Result<(Picture8, bool), String> {
    let (w, h) = d.dimensions();
    check(w, h)?;
    let turn = if turn { d.orientation().map_err(err)? } else { Orientation::NoTransforms };
    let color = d.color_type();
    let all = w as usize * h as usize * 4;
    let rgba = match color {
        ColorType::L8 | ColorType::La8 | ColorType::Rgb8 | ColorType::Rgba8 => {
            let channels = usize::from(color.channel_count());
            let mut rgba = Buffer::zeroed(all);
            d.read_image(&mut rgba[..all / 4 * channels]).map_err(err)?;
            match color {
                ColorType::L8 => spread(&mut rgba, |[l]| [l, l, l, 255]),
                ColorType::La8 => spread(&mut rgba, |[l, a]| [l, l, l, a]),
                ColorType::Rgb8 => spread(&mut rgba, |[r, g, b]| [r, g, b, 255]),
                _ => {}
            }
            rgba
        }
        _ => DynamicImage::from_decoder(d).map_err(err)?.into_rgba8().into_raw().into(),
    };
    let img = Picture8::from_raw(w, h, rgba).ok_or("invalid image buffer")?;
    Ok((turned(img, turn)?, color.has_alpha()))
}
/// From the last to the first, for none to be written over before it was read. In blocks, which the compiler makes
/// vectors of.
fn spread<const N: usize>(rgba: &mut [u8], to: impl Fn([u8; N]) -> [u8; 4]) {
    const BLOCK: usize = 64;
    let count = rgba.len() / 4;
    for start in (0..count).step_by(BLOCK).rev() {
        let len = BLOCK.min(count - start);
        let mut from = [[0; N]; BLOCK];
        from[..len].as_flattened_mut().copy_from_slice(&rgba[start * N..][..len * N]);
        for (out, px) in rgba[start * 4..][..len * 4].as_chunks_mut::<4>().0.iter_mut().zip(&from) {
            *out = to(*px);
        }
    }
}
fn turned(mut img: Picture8, by: Orientation) -> Result<Picture8, String> {
    use Orientation as O;
    match by {
        O::NoTransforms => {}
        O::Rotate180 => imageops::rotate180_in_place(&mut img),
        O::FlipHorizontal => imageops::flip_horizontal_in_place(&mut img),
        O::FlipVertical => imageops::flip_vertical_in_place(&mut img),
        O::Rotate90 | O::Rotate270 | O::Rotate90FlipH | O::Rotate270FlipH => {
            let (w, h) = img.dimensions();
            let mut new = Picture8::from_raw(h, w, Buffer::zeroed(img.len())).ok_or("invalid image buffer")?;
            if matches!(by, O::Rotate90 | O::Rotate90FlipH) {
                imageops::rotate90_in(&img, &mut new).map_err(err)?;
            } else {
                imageops::rotate270_in(&img, &mut new).map_err(err)?;
            }
            if matches!(by, O::Rotate90FlipH | O::Rotate270FlipH) {
                imageops::flip_horizontal_in_place(&mut new);
            }
            img = new;
        }
    }
    Ok(img)
}
fn raster(r: &Request, (img, alpha): (Picture8, bool), scale: f64) -> Result<Pixels, String> {
    let (w, h) = img.dimensions();
    let (width, height) = dimensions(r, f64::from(w) / scale, f64::from(h) / scale, scale, false)?;
    let mut rgba = img.into_raw();
    if alpha {
        for p in rgba.as_chunks_mut::<4>().0 {
            let a = u16::from(p[3]);
            for v in &mut p[..3] {
                *v = ((u16::from(*v) * a + 127) / 255) as u8
            }
        }
    }
    clip(r, resize(Pixels { width: w, height: h, rgba }, width, height))
}

/// What of a line each pixel of a line of another length is made of: from where on, and how much of each.
fn shares(from: u32, to: u32) -> Vec<(usize, Vec<f32>)> {
    let ratio = from as f32 / to as f32;
    let reach = ratio.max(1.);
    let one = |i: u32| {
        let center = (i as f32 + 0.5) * ratio;
        let left = ((center - reach).floor() as i64).clamp(0, i64::from(from) - 1);
        let right = ((center + reach).ceil() as i64).clamp(left + 1, i64::from(from));
        let center = center - 0.5;
        let all = (left..right).map(|i| (1. - ((i as f32 - center) / reach).abs()).max(0.));
        let mut all: Vec<f32> = all.skip_while(|w| *w == 0.).collect();
        let left = right as usize - all.len();
        all.truncate(all.iter().rposition(|w| *w != 0.).map_or(0, |last| last + 1));
        let sum: f32 = all.iter().sum();
        all.iter_mut().for_each(|w| *w /= sum);
        (left, all)
    };
    (0..to).map(one).collect()
}
/// Makes lines of another length.
enum Across {
    /// For a picture that isn't made much smaller: four for each, some of them nothing.
    Few(Vec<(usize, [f32; 4])>),
    Many(Vec<(usize, Vec<f32>)>),
}
impl Across {
    fn new(from: u32, to: u32) -> Self {
        let all = shares(from, to);
        let few = |(left, shares): &(usize, Vec<f32>)| {
            let at = (*left).min((from as usize).checked_sub(4)?);
            let mut four = [0.; 4];
            four.get_mut(left - at..left - at + shares.len())?.copy_from_slice(shares);
            Some((at, four))
        };
        match all.iter().map(few).collect() {
            Some(few) => Self::Few(few),
            None => Self::Many(all),
        }
    }
    fn line(&self, from: &[f32], to: &mut [u8]) {
        let from = from.as_chunks::<4>().0;
        match self {
            Self::Few(all) => blocks(all, to, |(left, shares)| sum(&from[*left..][..4], shares)),
            Self::Many(all) => blocks(all, to, |(left, shares)| sum(&from[*left..], shares)),
        }
    }
}
fn sum(from: &[[f32; 4]], shares: &[f32]) -> [f32; 4] {
    let mut sum = [0.; 4];
    for (v, share) in from.iter().zip(shares) {
        for c in 0..4 {
            sum[c] += v[c] * share;
        }
    }
    sum
}
/// Rounds some at a time, which the compiler makes vectors of.
fn blocks<T>(all: &[T], to: &mut [u8], one: impl Fn(&T) -> [f32; 4]) {
    const BLOCK: usize = 64;
    let mut sums = [[0.; 4]; BLOCK];
    for (all, to) in all.chunks(BLOCK).zip(to.chunks_mut(BLOCK * 4)) {
        for (sum, from) in sums.iter_mut().zip(all) {
            *sum = one(from);
        }
        for (to, v) in to.iter_mut().zip(sums.as_flattened()) {
            *to = byte(*v);
        }
    }
}
/// As `v.clamp(0., 255.).round() as u8`, without a call.
fn byte(v: f32) -> u8 {
    // From here on, a float has no room for a fraction: adding it rounds, but a half to the even one.
    const WHOLE: f32 = (1 << 23) as f32;
    let v = v.clamp(0., 255.);
    let near = v + WHOLE;
    (near.to_bits() + u32::from(v - (near - WHOLE) == 0.5)) as u8
}
/// As the `image` crate does it with its triangle filter, but row by row: that keeps the whole picture as floats in
/// between, four times what it was.
pub fn resize(p: Pixels, width: u32, height: u32) -> Pixels {
    if (p.width, p.height) == (width, height) {
        return p;
    }
    let across = Across::new(p.width, width);
    let row = p.width as usize * 4;
    let mut sums = vec![0f32; row];
    let mut rgba = Buffer::zeroed(width as usize * height as usize * 4);
    for ((top, shares), out) in shares(p.height, height).iter().zip(rgba.chunks_exact_mut(width as usize * 4)) {
        sums.fill(0.);
        for (line, share) in p.rgba[top * row..].chunks_exact(row).zip(shares) {
            for (sum, v) in sums.iter_mut().zip(line) {
                *sum += f32::from(*v) * share;
            }
        }
        across.line(&sums, out);
    }
    Pixels { width, height, rgba }
}
fn err(e: image::ImageError) -> String {
    e.to_string()
}
type Jpeg<'a> = zune_jpeg::JpegDecoder<zune_jpeg::zune_core::bytestream::ZCursor<&'a [u8]>>;

/// With its header read.
fn jpeg(bytes: &[u8]) -> Option<Jpeg<'_>> {
    use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    // As the `image` crate has it.
    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(usize::MAX)
        .set_max_height(usize::MAX)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = Jpeg::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    Some(decoder)
}
/// A progressive one: no line of it is done before all of its data was read.
fn is_progressive(decoder: &Jpeg<'_>) -> bool {
    decoder.buffers_all_coefficients() != Some(false)
}
/// Held by a worker while it decodes a large progressive JPEG, as what is kept of it until its end takes about as much
/// as the picture. Three at once would take three times that.
static PROGRESSIVE: Mutex<()> = Mutex::new(());

/// Only the lines down to the end of that part are decoded. None if the file is broken.
fn cut_out(mut decoder: Jpeg<'_>, (left, top, width, height): (usize, usize, u32, u32)) -> Option<Pixels> {
    use zune_jpeg::ScanlineReadStatus::RowsProcessed;
    let row = decoder.dimensions()?.0 * 4;
    let mut lines = vec![0; row * 18];
    let mut decoder = decoder.scanline_output();
    decoder.start().ok()?;
    let mut rgba = Buffer::zeroed(width as usize * height as usize * 4);
    let mut rows = rgba.chunks_exact_mut(width as usize * 4);
    let mut above = top;
    while above > 0 {
        let RowsProcessed { rows: count @ 1.. } = decoder.skip_scanlines(above).ok()? else { return None };
        above -= count;
    }
    while rows.len() > 0 {
        let RowsProcessed { rows: count @ 1.. } = decoder.read_scanlines(&mut lines, row).ok()? else { return None };
        for (line, out) in lines.chunks_exact(row).take(count).zip(&mut rows) {
            out.copy_from_slice(&line[left * 4..][..out.len()]);
        }
    }
    Some(Pixels { width, height, rgba })
}
/// Decodes at the least number of eighths that isn't smaller, as Qt does, and resizes that. What isn't much smaller
/// than the photo takes less memory line by line, which a progressive one doesn't come in. None if the file is broken.
fn smaller(mut decoder: Jpeg<'_>, width: u32, height: u32) -> Option<Picture8> {
    use zune_jpeg::JpegScale as S;
    let progressive = is_progressive(&decoder);
    let all = [S::Eighth, S::Quarter, S::ThreeEighths, S::Half, S::FiveEighths, S::ThreeQuarters, S::SevenEighths];
    let scaled = all.into_iter().take(if progressive { 7 } else { 4 }).find_map(|scale| {
        let (w, h) = decoder.scaled_dimensions(scale)?;
        (w >= width as usize && h >= height as usize).then_some((scale, w, h))
    });
    let Some((scale, w, h)) = scaled else {
        return if progressive { None } else { shrunk(decoder, width, height) };
    };
    let mut rgba = Buffer::zeroed(w * h * 4);
    decoder.decode_scaled_into(scale, &mut rgba).ok()?;
    drop(decoder);
    let p = resize(Pixels { width: w as u32, height: h as u32, rgba }, width, height);
    Picture8::from_raw(width, height, p.rgba)
}
/// Decodes some lines at a time and shrinks each as it comes, so that the whole photo is never in memory. The result is
/// that of [`resize`], but a photo that is turned afterwards can differ by 1 in single values. None if the file is
/// broken.
fn shrunk(mut decoder: Jpeg<'_>, width: u32, height: u32) -> Option<Picture8> {
    use zune_jpeg::ScanlineReadStatus::RowsProcessed;
    let (w, h) = decoder.dimensions()?;
    let (across, down) = (Across::new(w as u32, width), shares(h as u32, height));
    let row = w * 4;
    // With fewer, `zune-jpeg` copies those of a 4:2:0 photo once more.
    let mut lines = vec![0; row * 18];
    let mut decoder = decoder.scanline_output();
    let mut rgba = Buffer::zeroed(width as usize * height as usize * 4);
    let mut rows = down.iter().zip(rgba.chunks_exact_mut(width as usize * 4)).peekable();
    // The rows that the current line is a part of, and sums to use again.
    let (mut open, mut spare) = (VecDeque::new(), Vec::new());
    let mut y = 0;
    while y < h {
        let RowsProcessed { rows: count @ 1.. } = decoder.read_scanlines(&mut lines, row).ok()? else { return None };
        for line in lines.chunks_exact(row).take(count) {
            while let Some(((top, shares), out)) = rows.next_if(|((top, _), _)| *top == y) {
                let mut sums: Vec<f32> = spare.pop().unwrap_or_default();
                sums.clear();
                sums.resize(row, 0.);
                open.push_back((*top, shares, out, sums));
            }
            for (top, shares, _, sums) in &mut open {
                let share = shares[y - *top];
                for (sum, v) in sums.iter_mut().zip(line) {
                    *sum += f32::from(*v) * share;
                }
            }
            y += 1;
            while let Some((_, _, out, sums)) = open.pop_front_if(|(top, shares, ..)| *top + shares.len() == y) {
                across.line(&sums, out);
                spare.push(sums);
            }
        }
    }
    Picture8::from_raw(width, height, rgba)
}
// A JPEG can be larger than the canvas budget and still fit at sourceSize.
// Decode fewer samples per block. Progressive scans would still store the
// coefficients of the entire original, so keep the old limit for those.
fn jpeg_preview(r: &Request, bytes: &[u8], scale: f64, turn: Orientation) -> Result<Decoded, String> {
    use jpeg_decoder::{CodingProcess, Decoder, PixelFormat};
    let mut decoder = Decoder::new(bytes);
    decoder.set_max_decoding_buffer_size(IMAGE_BYTES);
    decoder.read_info().map_err(|e| e.to_string())?;
    let info = decoder.info().ok_or(UNREADABLE)?;
    if info.coding_process != CodingProcess::DctSequential {
        return Err(UNREADABLE.into());
    }
    let swapped = matches!(
        turn,
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH
    );
    let orient = |w, h| if swapped { (h, w) } else { (w, h) };
    let (w, h) = orient(u32::from(info.width), u32::from(info.height));
    let (width, height) = dimensions(r, f64::from(w) / scale, f64::from(h) / scale, scale, false)?;
    let (x, y) = orient(width, height);
    let (w, h) = decoder
        .scale(x.try_into().map_err(|_| UNREADABLE)?, y.try_into().map_err(|_| UNREADABLE)?)
        .map_err(|e| e.to_string())?;
    let (w, h) = (u32::from(w), u32::from(h));
    check(w, h)?;
    if !matches!(info.pixel_format, PixelFormat::L8 | PixelFormat::RGB24) {
        return Err(UNREADABLE.into());
    }
    let data = decoder.decode().map_err(|e| e.to_string())?;
    let count = w as usize * h as usize;
    if data.len() != count * info.pixel_format.pixel_bytes() {
        return Err(UNREADABLE.into());
    }
    let mut rgba = Buffer::zeroed(count * 4);
    rgba[..data.len()].copy_from_slice(&data);
    drop(data);
    if info.pixel_format == PixelFormat::L8 {
        spread(&mut rgba, |[l]| [l, l, l, 255]);
    } else {
        spread(&mut rgba, |[r, g, b]| [r, g, b, 255]);
    }
    let img = turned(Picture8::from_raw(w, h, rgba).ok_or(UNREADABLE)?, turn)?;
    let p = Pixels { width: img.width(), height: img.height(), rgba: img.into_raw() };
    Decoded::still(clip(r, resize(p, width, height))?, scale)
}

/// How many frames a GIF or an animated WebP has, by the lengths of its blocks alone. 0 for any other picture, also an
/// animated PNG, which is a still one to Qt. A last frame that is cut off counts, as in Qt.
fn count_frames(format: ImageFormat, bytes: &[u8]) -> usize {
    let byte = |at: usize| bytes.get(at).copied();
    let mut count = 0;
    match format {
        ImageFormat::Gif => {
            let colors = |flags: u8| if flags & 0x80 == 0 { 0 } else { 6 << (flags & 7) };
            let mut at = 13 + byte(10).map_or(0, colors);
            loop {
                at += match byte(at) {
                    // An extension.
                    Some(0x21) => 2,
                    Some(0x2c) => {
                        count += 1;
                        11 + byte(at + 9).map_or(0, colors)
                    }
                    _ => break,
                };
                // Its data comes in parts, the last of which is empty.
                while let Some(length) = byte(at) {
                    at += 1 + usize::from(length);
                    if length == 0 {
                        break;
                    }
                }
            }
        }
        // Without the flag for an animation, its frames are left alone and the picture is a still one.
        ImageFormat::WebP if bytes.get(12..16) == Some(b"VP8X") && byte(20).is_some_and(|flags| flags & 2 != 0) => {
            let mut at = 12_usize;
            while let Some([a, b, c, d, size @ ..]) = bytes.get(at..).and_then(|rest| rest.first_chunk::<8>()) {
                count += usize::from([*a, *b, *c, *d] == *b"ANMF");
                let size = u32::from_le_bytes(*size) as usize;
                at = at.saturating_add(8 + size % 2).saturating_add(size);
            }
        }
        _ => {}
    }
    count
}

pub fn decode(r: &Request, bytes: &[u8], scale: f64) -> Result<Decoded, String> {
    let Ok(format) = image::guess_format(bytes) else { return svg(r, bytes) };
    // A short RIFF can otherwise appear to end normally at the last complete frame.
    if format == ImageFormat::WebP
        && let Some(size) = bytes.get(4..8).and_then(|b| b.try_into().ok())
        && u32::from_le_bytes(size) as usize > bytes.len() - 8
    {
        return Err("incomplete WebP image".into());
    }
    // One that is cut off ends there, as for libjpeg: what came of its last line is shown.
    let ended;
    let bytes = if format == ImageFormat::Jpeg && !bytes.ends_with(&[255, 217]) {
        ended = [bytes, &[255, 217]].concat();
        &ended
    } else {
        bytes
    };
    let cursor = Cursor::new(bytes);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(IMAGE_BYTES as u64);
    // Iterating an animation allocates a canvas at the original size, before sourceSize is applied.
    fn canvas<D: ImageDecoder>(mut decoder: D, limits: &image::Limits) -> Result<D, String> {
        let (w, h) = decoder.dimensions();
        check(w, h)?;
        decoder.set_limits(limits.clone()).map_err(err)?;
        Ok(decoder)
    }
    let frames = match format {
        _ if !r.every_frame => None,
        ImageFormat::Gif => Some(canvas(gif::GifDecoder::new(cursor).map_err(err)?, &limits)?.into_frames()),
        ImageFormat::WebP => {
            let d = canvas(webp::WebPDecoder::new(cursor).map_err(err)?, &limits)?;
            d.has_animation().then(|| d.into_frames())
        }
        ImageFormat::Png => {
            let d = canvas(png::PngDecoder::new(cursor).map_err(err)?, &limits)?;
            if d.is_apng().map_err(err)? { Some(d.apng().map_err(err)?.into_frames()) } else { None }
        }
        _ => None,
    };
    if let Some(frames) = frames {
        let mut out =
            Decoded { frames: Vec::new(), count: 0, scale, sized: false, vectors: false, from: None, outlined: None };
        let mut total = 0;
        for f in frames {
            let f = match f {
                Ok(f) => f,
                // Qt displays the complete prefix of a cut GIF or APNG.
                // Never turn a resource limit or a failed first frame into success.
                Err(image::ImageError::Decoding(_) | image::ImageError::IoError(_))
                    if !out.frames.is_empty() && matches!(format, ImageFormat::Gif | ImageFormat::Png) =>
                {
                    break;
                }
                Err(e) => return Err(err(e)),
            };
            let delay = Duration::from(f.delay()).max(Duration::from_millis(10));
            let p = {
                let own = f.into_buffer();
                let img = Picture8::from_raw(own.width(), own.height(), own.into_raw().into());
                raster(r, (img.ok_or("invalid image buffer")?, true), scale)?
            };
            total += p.rgba.len();
            if total > IMAGE_BYTES {
                return Err("animation exceeds 256 MiB".into());
            }
            out.frames.push(Picture::new(p, delay));
        }
        if out.frames.is_empty() {
            return Err("empty animation".into());
        }
        out.count = out.frames.len();
        return Ok(out);
    }
    let mut d = ImageReader::with_format(Cursor::new(bytes), format).into_decoder().map_err(err)?;
    if format == ImageFormat::Gif {
        // A frame that isn't as wide as the picture is decoded apart from it, and can be larger.
        let (w, h) = d.dimensions();
        limits.reserve_buffer(w, h, ColorType::Rgba8).map_err(err)?;
        d.set_limits(limits).map_err(err)?;
    }
    let mut alone = None;
    if format == ImageFormat::Jpeg {
        let (w, h) = d.dimensions();
        let sized = r.size.w > 0. || r.size.h > 0.;
        let large = w as usize * h as usize >= 1 << 22;
        if sized && check(w, h).is_err() {
            let turn = if r.auto { d.orientation().map_err(err)? } else { Orientation::NoTransforms };
            drop(d);
            return jpeg_preview(r, bytes, scale, turn);
        }
        if (sized || large || !r.clip.is_empty())
            && let Some(decoder) = jpeg(bytes)
        {
            let progressive = is_progressive(&decoder);
            if large && progressive && crate::worker::is_one() {
                alone = Some(PROGRESSIVE.lock().unwrap_or_else(PoisonError::into_inner));
            }
            use Orientation as O;
            let turn = if r.auto { d.orientation().map_err(err)? } else { O::NoTransforms };
            let swapped = matches!(turn, O::Rotate90 | O::Rotate270 | O::Rotate90FlipH | O::Rotate270FlipH);
            let orient = |(w, h)| if swapped { (h, w) } else { (w, h) };
            let (w, h) = orient((w, h));
            let to = dimensions(r, f64::from(w) / scale, f64::from(h) / scale, scale, false)?;
            if to.0 < w && to.1 < h {
                // It has a copy of the file.
                drop(d);
                let (width, height) = orient(to);
                if let Some(img) = smaller(decoder, width, height) {
                    let (width, height) = to;
                    let rgba = turned(img, turn)?.into_raw();
                    return Decoded::still(clip(r, Pixels { width, height, rgba })?, scale);
                }
                d = ImageReader::with_format(Cursor::new(bytes), format).into_decoder().map_err(err)?;
            } else if to == (w, h)
                && turn == O::NoTransforms
                && !r.clip.is_empty()
                && !progressive
                && let Some(p) = cut_out(decoder, part(r, w, h)?)
            {
                return Decoded::still(p, scale);
            }
        }
    }
    let count = count_frames(format, bytes);
    let whole = still(d, r.auto && count == 0)?;
    drop(alone);
    let first = Decoded::still(raster(r, whole, scale)?, scale)?;
    Ok(Decoded { count: count.max(1), ..first })
}

#[cfg(test)]
mod tests {
    #[test]
    fn svg_references_may_share_but_not_revisit_an_ancestor() {
        let doc = |target| {
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
            <defs>
                <g id="a"><use href="#b"/></g>
                <g id="b"><use href="#{target}"/></g>
                <rect id="leaf" width="8" height="8"/>
            </defs>
            <use href="#a"/><use href="#b"/>
        </svg>"##
            )
        };
        assert!(parse_svg(doc("leaf").as_bytes(), None).is_ok());
        assert!(parse_svg(doc("a").as_bytes(), None).is_err());
    }

    #[test]
    fn icons_keep_their_proportions() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="4" height="2"/></svg>"#;
        let mut png = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(8, 4).write_to(&mut png, ImageFormat::Png).unwrap();
        let size = |bytes: &[u8], w, h| icon(bytes, None, w, h).map(|p| (p.width, p.height));
        assert_eq!(size(svg, 32, 32), Ok((32, 16)));
        assert_eq!(size(png.get_ref(), 32, 32), Ok((8, 4)));
        assert_eq!(size(png.get_ref(), 4, 4), Ok((4, 2)));
        assert!(size(b"no image", 4, 4).is_err());
    }

    use super::*;
    #[test]
    fn portable_pixmap_and_graymap() {
        for (bytes, expected) in [
            (b"P6\n1 1\n255\n\x11\x55\xaa".as_slice(), [17, 85, 170, 255]),
            (b"P5\n1 1\n255\n\x80".as_slice(), [128, 128, 128, 255]),
        ] {
            let image = decode(&request(), bytes, 1.).unwrap();
            let pixels = image.pixels(0).unwrap();
            assert_eq!(&pixels.rgba[..], &expected);
            assert!(decode(&request(), &bytes[..bytes.len() - 1], 1.).is_err());
        }
    }

    #[test]
    fn bare_formats_are_saved_as_qt_does() {
        let rgba =
            [0x80, 0x20, 0, 0x80, 0x10, 0x20, 0x30, 0xff, 0, 0, 0, 0, 1, 1, 1, 1, 0, 0, 0, 0, 0x20, 0x20, 0x20, 0x40];
        let pixels = Pixels { width: 3, height: 2, rgba: rgba.to_vec().into() };
        let saved = |ext| {
            let path = std::env::temp_dir().join(format!("dux-grab-{}.{ext}", std::process::id()));
            save(&pixels, &path).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            std::fs::remove_file(path).unwrap();
            bytes
        };
        assert_eq!(saved("ppm"), b"P6\n3 2\n255\n\x80\x20\0\x10\x20\x30\0\0\0\x01\x01\x01\0\0\0\x20\x20\x20");
        let bmp = b"BM\x4e\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x03\0\0\0\x02\0\0\0\x01\0\x18\0\0\0\0\0\x18\0\0\0\
            \xc4\x0e\0\0\xc4\x0e\0\0\0\0\0\0\0\0\0\0\x01\x01\x01\0\0\0\x20\x20\x20\0\0\0\0\x20\x80\x30\x20\x10\0\0\0\0\0\0";
        assert_eq!(saved("bmp"), bmp);
    }

    #[test]
    fn incomplete_images() {
        let r = request();
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::WebP,
            ImageFormat::Gif,
            ImageFormat::Ico,
            ImageFormat::Bmp,
        ] {
            let mut out = Cursor::new(Vec::new());
            DynamicImage::new_rgba8(8, 8).write_to(&mut out, format).unwrap();
            let bytes = out.into_inner();
            decode(&r, &bytes, 1.).unwrap_or_else(|e| panic!("{format:?}: {e}"));
            for data in [&bytes[..6], b"unfinished".as_slice()] {
                assert!(decode(&r, data, 1.).is_err(), "{format:?}");
                assert!(icon(data, None, 32, 32).is_err(), "{format:?}");
            }
        }
        let webp = include_bytes!("../../../tests/conformance/sprites/frames/colors.webp");
        assert!(decode(&r, &webp[..webp.len() * 3 / 4], 1.).is_err());
    }

    #[test]
    fn a_jpeg_shrinks_to_the_same_picture_in_any_state() {
        use image::ImageEncoder as _;
        let photo = image::RgbImage::from_fn(161, 90, |x, y| image::Rgb([(x + y) as u8, x as u8, (y * 2) as u8]));
        // To be turned by a quarter.
        let exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut bytes);
        encoder.set_exif_metadata(exif.to_vec()).unwrap();
        encoder.encode_image(&photo).unwrap();
        for file in [&bytes[..], &bytes[..bytes.len() / 2]] {
            for auto in [false, true] {
                let whole = decode(&Request { auto, ..request() }, file, 1.).unwrap().pixels(0).unwrap();
                let whole = Arc::into_inner(whole).unwrap();
                // The first at half the size, the other line by line.
                for (least, turned, upright, off) in [(40., (40, 72), (72, 40), 12), (60., (60, 107), (107, 60), 1)] {
                    let small = Request { auto, size: Size::new(least, least), preserve_aspect: true, ..request() };
                    let small = decode(&small, file, 1.).unwrap().pixels(0).unwrap();
                    let size = if auto { turned } else { upright };
                    assert_eq!((small.width, small.height), size);
                    let all = Pixels { width: whole.width, height: whole.height, rgba: whole.rgba.to_vec().into() };
                    let resized = resize(all, size.0, size.1);
                    let most = small.rgba.iter().zip(&resized.rgba[..]).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                    assert!(most <= off, "turned: {auto}, {least}, {} bytes, {most}", file.len());
                }
                // Cut out of it while it is decoded, or after.
                let clip = dux_scene::Rect::new(30., 20., 50., 60.);
                let part = decode(&Request { auto, clip, ..request() }, file, 1.).unwrap().pixels(0).unwrap();
                let same = super::clip(&Request { clip, ..request() }, whole).unwrap();
                assert!(part.rgba[..] == same.rgba[..], "turned: {auto}, {} bytes", file.len());
            }
        }
    }

    #[test]
    fn large_jpeg_decodes_at_preview_size_only() {
        // A flat gray block encodes as DC zero and end of block (00 1010).
        // Repeat four blocks per three bytes without allocating a large source.
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode(&[128; 64], 8, 8, image::ExtendedColorType::L8)
            .unwrap();
        let sof = bytes.windows(2).position(|m| m == [255, 192]).unwrap();
        bytes[sof + 5..sof + 9].copy_from_slice(&[0x20, 0x08, 0x20, 0x40]);
        assert!(bytes.ends_with(&[0x2b, 255, 217]));
        bytes.truncate(bytes.len() - 3);
        bytes.extend([0x28, 0xa2, 0x8a].repeat(1025 * 1032 / 4));
        bytes.extend([255, 217]);
        let mut r = request();
        assert!(decode(&r, &bytes, 1.).is_err());
        r.size.w = 129.;
        let d = decode(&r, &bytes, 1.).unwrap();
        assert_eq!((d.frames[0].width, d.frames[0].height), (129, 128));
    }

    fn request() -> Request {
        Request {
            url: String::new(),
            size: Size::default(),
            scale: 1.,
            auto: false,
            preserve_aspect: false,
            clip: Default::default(),
            provider: 0,
            in_full: false,
            every_frame: true,
        }
    }

    #[test]
    fn cut_animations_keep_complete_frames() {
        let r = request();
        for bytes in [
            &include_bytes!("../../../tests/conformance/sprites/frames/colors.gif")[..],
            &include_bytes!("../../../tests/conformance/sprites/frames/colors.png")[..],
        ] {
            let full = decode(&r, bytes, 1.).unwrap();
            for (end, count) in [(bytes.len() / 2, 1), (bytes.len() * 3 / 4, 2)] {
                let part = decode(&r, &bytes[..end], 1.).unwrap();
                assert_eq!(part.frames.len(), count);
                for i in 0..count {
                    assert_eq!(part.frames[i].delay, full.frames[i].delay);
                    assert_eq!(&part.pixels(i).unwrap().rgba[..], &full.pixels(i).unwrap().rgba[..]);
                }
            }
        }
    }

    #[test]
    fn an_image_takes_only_the_first_frame() {
        let first = Request { every_frame: false, ..request() };
        // One that is broken further on still shows, as in Qt.
        let mut webp = include_bytes!("../../../tests/conformance/sprites/frames/colors.webp").to_vec();
        let last = webp.windows(4).rposition(|w| w == b"ANMF").unwrap();
        webp[last + 42..].fill(0xff);
        assert_eq!(decode(&first, &webp, 1.).unwrap().count, 3);

        // All frames of this one would be 400 MB.
        let mut long = Vec::new();
        let mut gif = gif::GifEncoder::new(&mut long);
        for _ in 0..25 {
            gif.encode_frame(image::Frame::new(image::RgbaImage::new(8, 8))).unwrap();
        }
        drop(gif);
        long[6..10].copy_from_slice(&[2000_u16.to_le_bytes(); 2].concat());
        let long = decode(&first, &long, 1.).unwrap();
        assert_eq!((long.count, long.bytes()), (25, 2000 * 2000 * 4));
    }

    #[test]
    fn cut_still_images() {
        let r = request();
        let image = image::RgbImage::from_fn(160, 128, |x, y| image::Rgb([(x * y) as u8, x as u8, y as u8]));
        for format in [ImageFormat::Jpeg, ImageFormat::WebP, ImageFormat::Png] {
            let mut out = Cursor::new(Vec::new());
            image.write_to(&mut out, format).unwrap();
            let bytes = out.into_inner();
            let n = bytes.len();
            for end in [n / 4, n / 2, 3 * n / 4, 9 * n / 10, n - 12, n - 5, n - 4, n - 1, n] {
                let visible = match format {
                    ImageFormat::Jpeg => true,
                    ImageFormat::Png => end >= n - 4,
                    _ => end == n,
                };
                assert_eq!(decode(&r, &bytes[..end], 1.).is_ok(), visible, "{format:?} at {end}/{n}");
            }
        }
    }

    #[test]
    fn filter_budget_in_output_pixels() {
        let (tree, _) = parse_svg(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <filter id="f"><feGaussianBlur stdDeviation="1"/></filter>
            <rect width="8" height="8" filter="url(#f)"/></svg>"#,
            None,
        )
        .unwrap();
        assert!(layers_fit(tree.root(), tiny_skia::Transform::identity()).is_ok());
        assert!(layers_fit(tree.root(), tiny_skia::Transform::from_scale(6000., 6000.)).is_err());
    }

    #[test]
    fn image_input_budget() {
        assert!(check(60000, 60000).is_err());
        assert!(check(8192, 8192).is_ok());
        // Check the decision with a tiny budget, without reading a large file.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/decode.rs");
        assert!(read_limited(&path, 32).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn pipes_and_devices_are_refused() {
        let pipe = std::env::temp_dir().join(format!("dux-pipe-{}", std::process::id()));
        _ = std::fs::remove_file(&pipe);
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        assert!(read(Path::new("/dev/null")).is_err());
        let (tx, rx) = std::sync::mpsc::channel();
        let urls = ["file:///dev/null".into(), format!("file://{}", pipe.display())];
        std::thread::spawn(move || {
            for url in urls {
                _ = tx.send(file(&Request { url, ..request() }).err());
            }
        });
        let why = [(); 2].map(|()| rx.recv_timeout(Duration::from_secs(10)));
        std::fs::remove_file(&pipe).unwrap();
        assert_eq!(why, [UNREADABLE, UNOPENED].map(|why| Ok(Some(why.to_owned()))));
    }
    #[test]
    fn pictures_linked_from_an_svg() {
        let dir = std::env::temp_dir().join(format!("dux-linked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let red = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
        red.save(dir.join("red.png")).unwrap();
        red.save(dir.join("huge.png")).unwrap();
        let huge = std::fs::File::options().write(true).open(dir.join("huge.png")).unwrap();
        huge.set_len(IMAGE_BYTES as u64 + 1).unwrap();
        let svg = |inside: &str| {
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="1200">{inside}</svg>"#)
        };
        std::fs::write(dir.join("other.svg"), svg(r#"<rect width="1200" height="1200"/>"#)).unwrap();
        let links = ["red.png", "huge.png", "other.svg", "/dev/null"].iter().enumerate();
        let links =
            links.map(|(i, name)| format!(r#"<image href="{name}" x="{}" width="300" height="300"/>"#, i * 300));
        std::fs::write(dir.join("links.svg"), svg(&links.collect::<String>())).unwrap();

        // However long, it says where the links are.
        let url = format!("file://{}/links.svg?{}", dir.display(), "x".repeat(LONG));
        let d = file(&Request { url, ..request() }).unwrap();
        let drawn = || {
            let p = d.pixels(0).unwrap();
            [150, 450, 750, 1050].map(|x| p.rgba[(150 * 1200 + x) * 4 + 3] > 0)
        };
        assert_eq!(drawn(), [true, false, false, false]);
        assert!(d.let_go());
        assert_eq!(drawn(), [true, false, false, false], "decoded again");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn inline_images() {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let mut r = Request {
            url: "data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='8' height='8'%3E%3Crect width='8' height='8' fill='%23ff0000'/%3E%3C/svg%3E".into(),
            scale: 2.,
            ..request()
        };
        let svg = file(&r).unwrap();
        assert_eq!(svg.frames[0].width, 16);
        assert_eq!(svg.pixels(0).unwrap().rgba[..4], [255, 0, 0, 255]);
        let png = include_bytes!("../../../tests/conformance/sprites/frames/colors.png");
        r.url = format!("data:image/png;base64,{}", STANDARD.encode(png));
        assert_eq!(file(&r).unwrap().frames.len(), 3);
    }

    #[test]
    fn the_long_text_of_an_inline_picture_is_not_kept() {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        // Not compressed, so that all have texts of the same length.
        let request = |side: u32, shade: u8| {
            let mut bmp = Cursor::new(Vec::new());
            let picture = image::RgbImage::from_pixel(side, side, image::Rgb([shade; 3]));
            picture.write_to(&mut bmp, ImageFormat::Bmp).unwrap();
            let url = format!("data:image/bmp;base64,{}", STANDARD.encode(bmp.into_inner()));
            Request { url, size: Size::new(8., 8.), ..request() }
        };
        let [light, dark, never] = [200, 90, 7].map(|shade| request(200, shade));
        for r in [&light, &dark] {
            remember(r.clone(), Arc::new(file(r).unwrap()));
        }
        assert!(CACHE.lock().unwrap().entries.iter().all(|(k, _)| k.url.len() < 1 << 16));
        let shade = |r: &Request| cached(r).map(|d| d.pixels(0).unwrap().rgba[0]);
        assert_eq!([&light, &dark, &never].map(shade), [Some(200), Some(90), None]);
    }

    #[test]
    fn animated_formats() {
        let r = request();
        for data in [
            &include_bytes!("../../../tests/conformance/sprites/frames/colors.gif")[..],
            &include_bytes!("../../../tests/conformance/sprites/frames/colors.webp")[..],
            &include_bytes!("../../../tests/conformance/sprites/frames/colors.png")[..],
        ] {
            let d = decode(&r, data, 1.).unwrap();
            assert_eq!(d.frames.len(), 3);
            for (i, channel) in [0, 2, 1].into_iter().enumerate() {
                let p = d.pixels(i).unwrap();
                assert_eq!((p.width, p.height), (6, 4));
                assert!(p.rgba[channel] > 110);
                assert_eq!(d.frames[i].delay, Duration::from_millis(80));
            }
        }
    }

    #[test]
    fn a_large_picture_outlives_its_file() {
        let dir = std::env::temp_dir().join(format!("dux-let-go-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let save = |name: &str, side: u32, shade: u8| {
            let path = dir.join(name);
            image::RgbaImage::from_pixel(side, side, image::Rgba([shade; 4])).save(&path).unwrap();
            path
        };
        let request = |path: &std::path::Path| Request { url: format!("file://{}", path.display()), ..request() };
        let small = file(&request(&save("small.png", 256, 255))).unwrap();
        assert!(!small.let_go() && !small.is_gone());

        type Change<'a> = &'a dyn Fn(&std::path::Path);
        let changes: [(&str, Change<'_>); 4] = [
            ("deleted.png", &|p| std::fs::remove_file(p).unwrap()),
            ("replaced.png", &|p| std::fs::rename(save("other.png", 1200, 7), p).unwrap()),
            ("rewritten.png", &|_| drop(save("rewritten.png", 1200, 7))),
            ("truncated.png", &|p| std::fs::write(p, "").unwrap()),
        ];
        for (name, change) in changes {
            let path = save(name, 1200, 255);
            let r = request(&path);
            let d = Arc::new(file(&r).unwrap());
            remember(r.clone(), d.clone());
            assert!(d.let_go() && d.is_gone() && d.bytes() == 0, "{name}");
            // Someone shows it, so the texture is there.
            assert!(Arc::ptr_eq(&cached(&r).unwrap(), &d));
            change(&path);
            assert!(d.pixels(0).unwrap().rgba.iter().all(|v| *v == 255), "{name}");
            assert!(!d.is_gone() && d.let_go());
            drop(d);
            assert!(cached(&r).is_none(), "nobody has the pixels");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pictures_that_nobody_shows_are_not_kept() {
        let request = |name: &str, i: u32| Request { url: format!("{name}-of-this-test/{i}"), ..request() };
        let there = |name: &str| {
            let c = CACHE.lock().unwrap();
            c.entries.iter().filter(|(k, _)| k.url.starts_with(&format!("{name}-of-this-test"))).count()
        };
        let square = |side: u32| Pixels { width: side, height: side, rgba: vec![9; (side * side * 4) as usize].into() };
        // A slide show of wallpapers. The renderer has the pixels of each, until the next one comes.
        let mut shown = None;
        for i in 0..5 {
            let r = request("wallpaper", i);
            let mut d = Decoded::still(square(1200), 1.).unwrap();
            d.from = Some((r.clone(), Buffer::copy_of(&[0; 5000]), 1.));
            let d = Arc::new(d);
            assert_eq!(d.held(), 1200 * 1200 * 4 + 5000);
            remember(r, d.clone());
            assert!(d.let_go() && d.held() == 5000);
            shown = Some(d);
            assert!(there("wallpaper") <= 2, "{} after {i}", there("wallpaper"));
        }
        assert!(cached(&request("wallpaper", 4)).is_some());
        drop(shown);
        // Its file is about as large as its pixels, so nothing lets go of them before.
        remember(request("photo", 0), Arc::new(Decoded::still(square(1200), 1.).unwrap()));
        forget_drawings();
        assert_eq!(there("photo"), 0);
        // Small ones stay for the next popup, but for one that can't be shown again.
        for i in 0..2 {
            remember(request("icon", i), Arc::new(Decoded::still(square(8), 1.).unwrap()));
        }
        assert_eq!((there("wallpaper"), there("icon")), (0, 2));
        forget(&request("icon", 0).url);
        assert!(cached(&request("icon", 0)).is_none() && cached(&request("icon", 1)).is_some());
    }

    #[test]
    fn resizes_as_the_image_crate() {
        let shade = |x: u32, y: u32| {
            image::Rgba([((x * 37) ^ (y * 11)) as u8, (x * y) as u8, (x + y * 5) as u8, (y * 9) as u8])
        };
        for ((w, h), to) in [((97, 61), (40, 23)), ((40, 23), (97, 61)), ((64, 9), (1, 30)), ((5, 7), (5, 3))] {
            let own = image::RgbaImage::from_fn(w, h, shade);
            let theirs = imageops::resize(&own, to.0, to.1, imageops::FilterType::Triangle);
            let ours = resize(Pixels { width: w, height: h, rgba: own.into_raw().into() }, to.0, to.1);
            assert!(ours.rgba[..] == theirs.as_raw()[..], "{w}x{h} to {to:?}");
        }
    }

    #[test]
    fn turns_and_spreads_as_the_image_crate() {
        let picture =
            image::RgbaImage::from_fn(6, 4, |x, y| image::Rgba([x as u8 * 40, y as u8 * 60, 9, 255 - x as u8]));
        for by in (1..=8).filter_map(Orientation::from_exif) {
            let mut theirs = DynamicImage::ImageRgba8(picture.clone());
            theirs.apply_orientation(by);
            let own = Picture8::from_raw(6, 4, picture.as_raw().clone().into()).unwrap();
            let ours = turned(own, by).unwrap();
            assert!(ours.dimensions() == (theirs.width(), theirs.height()), "{by:?}");
            assert!(ours.as_raw()[..] == theirs.as_bytes()[..], "{by:?}");
        }
        let whole = DynamicImage::ImageRgba8(picture);
        let all = [
            whole.clone(),
            whole.to_luma8().into(),
            whole.to_luma_alpha8().into(),
            whole.to_rgb8().into(),
            whole.to_rgba16().into(),
        ];
        for img in all {
            let mut png = Cursor::new(Vec::new());
            img.write_to(&mut png, ImageFormat::Png).unwrap();
            let d = ImageReader::with_format(Cursor::new(png.get_ref()), ImageFormat::Png).into_decoder().unwrap();
            let (ours, alpha) = still(d, false).unwrap();
            assert!(
                ours.as_raw()[..] == img.to_rgba8().as_raw()[..] && alpha == img.color().has_alpha(),
                "{:?}",
                img.color()
            );
        }
    }

    #[test]
    #[ignore = "measures"]
    fn what_decoding_again_costs() {
        for side in [256, 512, 640, 1000, 2000] {
            let picture = image::RgbImage::from_fn(side, side, |x, y| {
                image::Rgb([((x * 7) ^ (y * 3)) as u8, (x / 3 + y / 5) as u8, (x * y / 97) as u8])
            });
            for f in [ImageFormat::Jpeg, ImageFormat::Png] {
                let mut out = Cursor::new(Vec::new());
                DynamicImage::ImageRgb8(picture.clone()).write_to(&mut out, f).unwrap();
                let r = request();
                let start = std::time::Instant::now();
                (0..5).for_each(|_| drop(decode(&r, out.get_ref(), 1.).unwrap()));
                println!("{side} {f:?} {:?}, {} bytes", start.elapsed() / 5, out.get_ref().len());
            }
        }
    }

    #[test]
    fn formats_and_alpha() {
        let mut r = request();
        for f in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP, ImageFormat::Ico] {
            let mut out = Cursor::new(Vec::new());
            let mut im = DynamicImage::new_rgb8(16, 16);
            if f != ImageFormat::Jpeg {
                im = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(16, 16, image::Rgba([255, 0, 0, 128])))
            }
            im.write_to(&mut out, f).unwrap();
            let d = decode(&r, out.get_ref(), 1.).unwrap();
            let p = d.pixels(0).unwrap();
            assert_eq!((p.width, p.height), (16, 16));
            if f == ImageFormat::Png {
                assert_eq!(p.rgba[..4], [128, 0, 0, 128])
            }
        }
        r.size = Size::new(12., 0.);
        r.scale = 2.;
        let d = decode(&r, include_bytes!("../../../tests/conformance/quick/visual_image/sample.svg"), 1.).unwrap();
        let p = d.pixels(0).unwrap();
        assert_eq!((p.width, p.height), (24, 12));
        r.size = Size::default();
        r.scale = 1.;
        // A picture within one.
        let png =
            "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGP4z8DwH4QZYAwAR8oH+WdZbrcAAAAASUVORK5CYII=";
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><image width="4" height="4" href="data:image/png;base64,{png}"/></svg>"#
        );
        let d = decode(&r, svg.as_bytes(), 1.).unwrap();
        assert_eq!(d.pixels(0).unwrap().rgba[20..24], [255, 0, 0, 255]);
    }
}
