//! [`ClientBuffers`]: the pictures of other processes, drawn from the GPU's memory where they are, or uploaded.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::os::fd::{AsFd, BorrowedFd};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError, Weak as ArcWeak};

use dux_scene::{
    ClientBuffers, ClientDmabuf, ClientFrame, ClientGpu, ClientMemory, ClientSurface, ClientTold, Frame, Rect,
};
use rune_gpu::{self as gpu, TextureFormat};
use rune_media_surface::NativeSurface;
use rune_media_surface::native_surface::SurfaceImportPath;
use rune_media_surface::native_surface::linux::{
    DRM_FORMAT_ABGR8888, DRM_FORMAT_ARGB8888, DRM_FORMAT_XBGR8888, DRM_FORMAT_XRGB8888, Dmabuf, DmabufBuffer,
    DmabufPlane,
};

use super::desktop::fresh;
use super::{Later, RunePlatform};
use crate::gpu::{FORMAT, drop_when_done};
use crate::render::{ClientNews, ClientPicture, ClientPixels, Like, Painter};

/// More parts of a picture than this count as all of it.
const PARTS: usize = 256;
/// No driver has more.
const PLANES: usize = 4;

/// How a DRM format is uploaded, and whether what it has in place of alpha says nothing.
fn format_of(drm: u32) -> Option<(TextureFormat, bool)> {
    match drm {
        DRM_FORMAT_ARGB8888 => Some((TextureFormat::Bgra8Unorm, false)),
        DRM_FORMAT_XRGB8888 => Some((TextureFormat::Bgra8Unorm, true)),
        DRM_FORMAT_ABGR8888 => Some((TextureFormat::Rgba8Unorm, false)),
        DRM_FORMAT_XBGR8888 => Some((TextureFormat::Rgba8Unorm, true)),
        _ => None,
    }
}

/// The pixels that a part touches, within a picture of `size`.
fn pixels_of(r: &Rect, size: (u32, u32)) -> [u32; 4] {
    // Of a number that is none this makes 0.
    let side = |from: f64, to: f64, max: u32| {
        let from = (from.floor().max(0.0) as u32).min(max);
        (from, (to.ceil().max(0.0) as u32).clamp(from, max) - from)
    };
    let ((x, w), (y, h)) = (side(r.x, r.right(), size.0), side(r.y, r.bottom(), size.1));
    [x, y, w, h]
}

/// Keeps a buffer with us until the last of these is gone: one is with what is shown, and one with each frame that the
/// GPU hasn't drawn yet. Ends on any thread.
struct Lease(Mutex<Option<Box<dyn Send>>>);

impl Lease {
    fn new(theirs: Box<dyn Send>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(Some(theirs))))
    }

    /// For the same buffer once more.
    fn renew(&self, theirs: Box<dyn Send>) {
        let before = self.0.lock().unwrap_or_else(PoisonError::into_inner).replace(theirs);
        drop(before);
    }
}

enum Memory {
    /// The GPU has its own, but that can be lost.
    Pixels(Arc<dyn AsRef<[u8]> + Send + Sync>),
    Gpu {
        buffer: Arc<dyn ClientDmabuf>,
        lease: Arc<Lease>,
        surface: NativeSurface,
    },
}

/// The last picture, to draw again on another GPU.
struct Shown {
    commit: u64,
    serial: u64,
    size: (u32, u32),
    format: u32,
    memory: Memory,
}

/// A buffer of another process for as long as that has it, and as the importer knows it: that keeps what it made of it
/// for as long as ours is there.
struct Known {
    theirs: ArcWeak<dyn ClientDmabuf>,
    ours: Arc<DmabufBuffer>,
}

/// Textures of other processes that can be seen in a frame, each with the commit it has the picture of. Only those whose
/// owner waits to hear of it.
pub(super) type Shows = Vec<(u64, u64)>;

/// One surface of a client.
struct Place {
    id: u64,
    platform: Weak<RunePlatform>,
    told: Rc<dyn Fn(ClientTold)>,
    shown: RefCell<Option<Shown>>,
    /// The commits whose picture was drawn last, and told last.
    drawn: Cell<Option<u64>>,
    presented: Cell<Option<u64>>,
}

#[derive(Default)]
pub(crate) struct Clients {
    all: RefCell<BTreeMap<u64, Weak<Place>>>,
    buffers: RefCell<Vec<Known>>,
    /// `Offscreen::times_lost` when the GPU last had all their pictures.
    settled: Cell<u64>,
    /// One came while there was no GPU.
    lacks: Cell<bool>,
}

/// What draws them.
pub(super) struct Buffers(pub Weak<RunePlatform>);

impl ClientBuffers for Buffers {
    fn gpu(&self) -> Option<ClientGpu> {
        let exporter = self.0.upgrade()?.exporter()?;
        let (major, minor) = exporter.render_node()?;
        let device = rustix::fs::makedev(major, minor);
        let node = PathBuf::from(format!("/dev/dri/renderD{minor}"));
        if rustix::fs::stat(&node).ok()?.st_rdev != device {
            return None;
        }
        let formats: Vec<_> = exporter.sampled().iter().filter(|f| format_of(f.0).is_some()).copied().collect();
        (!formats.is_empty()).then_some(ClientGpu { node, device, formats })
    }

    fn surface(&self, told: Rc<dyn Fn(ClientTold)>) -> Rc<dyn ClientSurface> {
        let place = Rc::new(Place {
            id: fresh(),
            platform: self.0.clone(),
            told,
            shown: RefCell::default(),
            drawn: Cell::default(),
            presented: Cell::default(),
        });
        if let Some(p) = self.0.upgrade() {
            p.clients.all.borrow_mut().insert(place.id, Rc::downgrade(&place));
            place.set(&p, None);
        }
        place
    }
}

impl ClientSurface for Place {
    fn texture(&self) -> u64 {
        self.id
    }

    fn show(&self, frame: Option<ClientFrame>) {
        let Some(p) = self.platform.upgrade() else { return };
        // What is there is there again before this goes on from it.
        p.clients.restore(&p);
        let Some(frame) = frame else {
            let before = self.shown.take();
            self.set(&p, None);
            drop(before);
            return;
        };
        if let Err(why) = self.put(&p, frame) {
            self.tell(&p, ClientTold::Refused(why));
        }
    }
}

impl Place {
    fn set(&self, p: &RunePlatform, picture: Option<(u64, ClientPicture)>) {
        match p.draw.with(|painter| painter.set_client(self.id, picture)) {
            Ok(Err(why)) => return self.refused(p, why),
            Ok(Ok(())) => {}
            Err(why) => {
                p.complain(&why);
                p.clients.lacks.set(true);
            }
        }
        p.windows().iter().for_each(|w| w.external_changed(self.id));
    }

    fn put(&self, p: &RunePlatform, frame: ClientFrame) -> Result<(), String> {
        let ClientFrame { commit, serial, size, format, memory } = frame;
        let (as_uploaded, opaque) = format_of(format).ok_or_else(|| format!("no pictures in format {format:#x}"))?;
        if size.0 == 0 || size.1 == 0 {
            return Err("an empty picture".into());
        }
        let shown = self.shown.borrow();
        let same = shown.as_ref().is_some_and(|s| s.serial == serial);
        let (memory, picture) = match memory {
            ClientMemory::Pixels { bytes, damage } => {
                let like = Like { size, format: as_uploaded, opaque };
                let damage = damage.filter(|d| d.len() <= PARTS);
                let damage = damage.map(|d| d.iter().map(|r| pixels_of(r, size)).collect());
                let kept = Memory::Pixels(bytes.clone());
                let picture = match same {
                    true => ClientPicture::Again { changed: false },
                    false => ClientPicture::Pixels(ClientPixels { bytes, like, damage }),
                };
                (kept, picture)
            }
            ClientMemory::Gpu { buffer, lease } => {
                let ours = p.clients.ours(p, &buffer, size, format)?;
                let (before, lease) = match shown.as_ref().filter(|s| s.size == size && s.format == format) {
                    Some(Shown { memory: Memory::Gpu { buffer: shown, lease: held, surface }, .. })
                        if Arc::ptr_eq(shown, &buffer) =>
                    {
                        held.renew(lease);
                        (Some(surface), held.clone())
                    }
                    _ => (None, Lease::new(lease)),
                };
                // A copy that was made for one frame is of what was in it then.
                let goes_on = |s: &&NativeSurface| same || !is_copied(s);
                let (surface, picture) = match before.filter(goes_on) {
                    Some(surface) => (surface.clone(), ClientPicture::Again { changed: !same }),
                    None => {
                        let surface = drawn_where_it_is(p, &ours, &lease)?;
                        (surface.clone(), ClientPicture::Gpu(surface))
                    }
                };
                (Memory::Gpu { buffer, lease, surface }, picture)
            }
        };
        drop(shown);
        let before = self.shown.replace(Some(Shown { commit, serial, size, format, memory }));
        self.set(p, Some((commit, picture)));
        drop(before);
        Ok(())
    }

    /// Hands the last picture to a GPU that doesn't have it.
    fn put_again(&self, p: &RunePlatform) {
        let mut shown = self.shown.borrow_mut();
        let picture = shown.as_mut().map(|s| {
            let picture = match &mut s.memory {
                Memory::Pixels(bytes) => {
                    let (format, opaque) = format_of(s.format).ok_or("another format")?;
                    let like = Like { size: s.size, format, opaque };
                    ClientPicture::Pixels(ClientPixels { bytes: bytes.clone(), like, damage: None })
                }
                Memory::Gpu { buffer, lease, surface } => {
                    *surface = drawn_where_it_is(p, &p.clients.ours(p, buffer, s.size, s.format)?, lease)?;
                    ClientPicture::Gpu(surface.clone())
                }
            };
            Ok((s.commit, picture))
        });
        drop(shown);
        match picture.transpose() {
            Ok(picture) => self.set(p, picture),
            Err(why) => {
                self.set(p, None);
                self.refused(p, why);
            }
        }
    }

    /// The one before stays, and the next counts as another one.
    fn refused(&self, p: &RunePlatform, why: String) {
        let before = self.shown.take();
        drop(before);
        self.tell(p, ClientTold::Refused(why));
    }

    fn tell(&self, p: &RunePlatform, what: ClientTold) {
        let Some(me) = p.clients.get(self.id) else { return };
        let me = Rc::downgrade(&me);
        p.later(Later::Call(Box::new(move || {
            if let Some(me) = me.upgrade() {
                (me.told)(what);
            }
        })));
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let Some(p) = self.platform.upgrade() else { return };
        p.clients.all.borrow_mut().remove(&self.id);
        if let Err(why) = p.draw.with(|painter| painter.drop_client(self.id)) {
            p.complain(&why);
        }
        p.windows().iter().for_each(|w| w.external_changed(self.id));
        let before = self.shown.take();
        drop(before);
        p.clients.forget_gone(&p);
    }
}

fn imported(theirs: &Arc<dyn ClientDmabuf>, size: (u32, u32), format: u32) -> Result<Arc<DmabufBuffer>, String> {
    let modifier = theirs.modifier();
    let planes = theirs.planes();
    if planes.len() > PLANES {
        return Err("it has too many planes".into());
    }
    let plane = |(file, offset, stride): (BorrowedFd<'_>, u32, u32)| {
        Ok(DmabufPlane { fd: file.try_clone_to_owned().map_err(|e| e.to_string())?, offset, stride, modifier })
    };
    let planes = planes.into_iter().map(plane).collect::<Result<_, String>>()?;
    Ok(Arc::new(DmabufBuffer::from_planes(planes, size.into(), format)?))
}

fn is_copied(surface: &NativeSurface) -> bool {
    surface.last_import_path().is_some_and(|path| path != SurfaceImportPath::Direct)
}

fn drawn_where_it_is(p: &RunePlatform, ours: &Arc<DmabufBuffer>, lease: &Arc<Lease>) -> Result<NativeSurface, String> {
    let (surface, lease) = (NativeSurface::new(), lease.clone());
    let device = p.draw.with(|painter| painter.gpu.device.clone()).ok();
    // The lease is also dropped if it is never drawn.
    let frame = Dmabuf::new(ours.clone()).on_read(move |read| {
        // Rune gave up on the GPU then, which may read it still.
        if let Some(device) = device.filter(|_| read.is_err()) {
            drop_when_done(&device, lease);
        }
    });
    surface.push_dmabuf(frame, fresh())?;
    Ok(surface)
}

impl Clients {
    fn get(&self, id: u64) -> Option<Rc<Place>> {
        self.all.borrow().get(&id)?.upgrade()
    }

    /// The one buffer of ours for one of theirs. Each holds its files open and is imported anew.
    fn ours(
        &self,
        p: &RunePlatform,
        theirs: &Arc<dyn ClientDmabuf>,
        size: (u32, u32),
        format: u32,
    ) -> Result<Arc<DmabufBuffer>, String> {
        self.forget_gone(p);
        // Without a GPU this is asked again once there is one.
        if p.draw.with(|_| ()).is_ok() {
            let (exporter, modifier) = (p.exporter().ok_or("the GPU doesn't share its memory")?, theirs.modifier());
            if !exporter.sampled().contains(&(format, modifier)) {
                return Err(format!("no pictures in format {format:#x} with layout {modifier:#x}"));
            }
        }
        let mut buffers = self.buffers.borrow_mut();
        let known = buffers.iter().position(|b| std::ptr::addr_eq(b.theirs.as_ptr(), Arc::as_ptr(theirs)));
        if let Some(ours) = known.map(|i| &buffers[i].ours)
            && ours.size() == <[u32; 2]>::from(size)
            && ours.fourcc() == format
        {
            return Ok(ours.clone());
        }
        let ours = imported(theirs, size, format)?;
        known.map(|i| buffers.swap_remove(i));
        buffers.push(Known { theirs: Arc::downgrade(theirs), ours: ours.clone() });
        Ok(ours)
    }

    /// Lets go of the buffers whose owner did.
    fn forget_gone(&self, p: &RunePlatform) {
        let mut buffers = self.buffers.borrow_mut();
        let before = buffers.len();
        buffers.retain(|b| b.theirs.strong_count() > 0);
        if buffers.len() < before {
            _ = p.draw.with(Painter::forget_gone);
        }
    }

    /// Sees to it that no more pictures are kept than are needed. To call each time around the loop.
    pub fn settle(&self, p: &RunePlatform) {
        self.restore(p);
        if !self.all.borrow().is_empty() {
            let windows = p.windows();
            _ = p.draw.with(|painter| painter.forget_unseen(|id| windows.iter().any(|w| w.shows_external(id))));
        }
    }

    /// Sees to it that a GPU has all pictures that came in place of a lost one, or later than they did.
    fn restore(&self, p: &RunePlatform) {
        self.forget_gone(p);
        // Whether it was lost shows only once it is used.
        if self.all.borrow().is_empty() || p.draw.with(|_| ()).is_err() {
            return;
        }
        if self.settled.get() == p.draw.times_lost() && !self.lacks.get() {
            return;
        }
        self.settled.set(p.draw.times_lost());
        self.lacks.set(false);
        // What was made of the lost one still has buffers.
        p.exporter();
        let all: Vec<_> = self.all.borrow().values().filter_map(Weak::upgrade).collect();
        all.iter().for_each(|place| place.put_again(p));
    }

    /// What the last paint did with their pictures.
    pub fn drawn(&self, p: &RunePlatform, painter: &mut Painter) -> Shows {
        for ClientNews { id, drawn, refused } in painter.client_news() {
            let Some(place) = self.get(id) else { continue };
            place.drawn.set(drawn.or(place.drawn.get()));
            if let Some(why) = refused {
                place.refused(p, why);
            }
        }
        let untold = |id: &u64| {
            let place = self.get(*id)?;
            Some((*id, place.drawn.get().filter(|_| place.drawn.get() > place.presented.get())?))
        };
        painter.external_shown().iter().filter_map(untold).collect()
    }

    /// A frame that shows these went to a screen.
    pub fn presented(&self, p: &RunePlatform, shows: &[(u64, u64)]) {
        for &(id, commit) in shows {
            if let Some(place) = self.get(id).filter(|place| Some(commit) > place.presented.get()) {
                place.presented.set(Some(commit));
                place.tell(p, ClientTold::Presented(commit));
            }
        }
    }
}

/// Memory of our own GPU, as another process would share it.
struct Filled(super::export::Shared);

impl ClientDmabuf for Filled {
    fn modifier(&self) -> u64 {
        self.0.modifier
    }

    fn planes(&self) -> Vec<(BorrowedFd<'_>, u32, u32)> {
        let first = (self.0.offset, self.0.stride);
        let all = std::iter::once(first).chain(self.0.more.iter().copied());
        all.map(|(offset, stride)| (self.0.fd.as_fd(), offset, stride)).collect()
    }
}

impl RunePlatform {
    /// A frame as a client with the same GPU draws and has it, in this format and, if given, this layout. To test with.
    /// `None` where it can't be drawn so.
    #[doc(hidden)]
    pub fn client_picture(
        &self,
        frame: &Frame,
        format: u32,
        modifier: Option<u64>,
    ) -> Option<Result<Arc<dyn ClientDmabuf>, String>> {
        let exporter = self.exporter().filter(|_| format_of(format).is_some_and(|f| f.0 == FORMAT))?;
        let of_it = exporter.sampled().iter().filter(|(f, m)| *f == format && modifier.is_none_or(|only| only == *m));
        let modifiers: Vec<_> = of_it.map(|(_, m)| *m).filter(|m| exporter.draws(*m)).collect();
        let size = (frame.size.w as u32, frame.size.h as u32);
        let draw = |texture: &gpu::Texture, hand_over: &mut dyn FnMut(&mut gpu::CommandEncoder)| {
            let view = texture.create_view(&Default::default());
            _ = self.draw.with(|p| p.paint(frame, 1.0, &view, size, |encoder| hand_over(encoder)));
        };
        let made = || exporter.drawn_as(size, (format, &modifiers), draw);
        let shared = (!modifiers.is_empty()).then(made)?;
        Some(shared.map(|shared| Arc::new(Filled(shared)) as Arc<dyn ClientDmabuf>))
    }
}

#[cfg(test)]
mod tests {
    use dux_scene::{Cmd, Color, DisplayList, ImageCmd, Sampling, Size, TextureSource};

    use super::super::export::Exporter;
    use super::*;
    use crate::render::Warm;

    /// Without it the GPU could read what the other process draws at that time.
    #[test]
    fn a_picture_is_still_handed_over_when_another_goes_in_the_same_paint() {
        let _turn = crate::gpu::turn();
        let mut p = Painter::new(Warm::new(false).unwrap(), Rc::default());
        let Some(exporter) = Exporter::new(&p.gpu.adapter, &p.gpu.device) else {
            return eprintln!("skipped: the GPU doesn't share its memory");
        };
        let (size, format) = ((16, 16), DRM_FORMAT_ARGB8888);
        let layouts: Vec<_> = exporter.sampled().iter().filter(|f| f.0 == format).map(|f| f.1).collect();
        let layouts: Vec<_> = layouts.into_iter().filter(|m| exporter.draws(*m)).collect();
        let shared = |p: &mut Painter| {
            let clear = |texture: &gpu::Texture, hand_over: &mut dyn FnMut(&mut gpu::CommandEncoder)| {
                let frame = Frame { list: Rc::default(), size: Size::new(16.0, 16.0), clear: Color::WHITE };
                let view = texture.create_view(&Default::default());
                p.paint(&frame, 1.0, &view, size, |encoder| hand_over(encoder));
            };
            let made = exporter.drawn_as(size, (format, &layouts), clear).unwrap();
            let theirs: Arc<dyn ClientDmabuf> = Arc::new(Filled(made));
            let surface = NativeSurface::new();
            surface.push_dmabuf(Dmabuf::new(imported(&theirs, size, format).unwrap()), fresh()).unwrap();
            Some((1, ClientPicture::Gpu(surface)))
        };
        let (one, two) = (shared(&mut p), shared(&mut p));
        p.set_client(1, one).unwrap();
        p.set_client(2, two).unwrap();
        let all = Rect::new(0.0, 0.0, 16.0, 16.0);
        let of = |id| {
            let (source, radii, sampling) = (TextureSource::External(id), [0.0; 4], Sampling::default());
            Cmd::from(ImageCmd { source, src: all, dst: all, radii, sampling, tint: Color::WHITE })
        };
        let list = Rc::new(DisplayList { cmds: vec![of(1), of(2)] });
        let frame = Frame { list, size: Size::new(16.0, 16.0), clear: Color::BLACK };
        p.prepare(&frame, 1.0, size);
        assert!(p.hands_over());
        p.draw(None, |_| {});
        let like = Like { size, format: TextureFormat::Bgra8Unorm, opaque: false };
        let pixels = ClientPixels { bytes: Arc::new(vec![9; 16 * 16 * 4]), like, damage: None };
        p.set_client(2, Some((2, ClientPicture::Pixels(pixels)))).unwrap();
        p.prepare(&frame, 1.0, size);
        assert!(p.hands_over());
        p.draw(None, |_| {});
    }

    #[test]
    fn damage_stays_within_the_picture() {
        let of = |x, y, w, h| pixels_of(&Rect::new(x, y, w, h), (100, 50));
        assert_eq!(of(1.5, 2.0, 3.0, 4.0), [1, 2, 4, 4]);
        assert_eq!(of(-10.0, 40.0, 1e300, 1e300), [0, 40, 100, 10]);
        assert_eq!(of(200.0, 60.0, 5.0, 5.0), [100, 50, 0, 0]);
        assert_eq!(of(10.0, 10.0, -5.0, f64::NAN), [10, 10, 0, 0]);
    }
}
