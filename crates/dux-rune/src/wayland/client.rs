//! [`ClientBuffers`]: the pictures of other processes, drawn from the GPU's memory where they are, or uploaded.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::os::fd::{AsFd, BorrowedFd};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError, Weak as ArcWeak};

use dux_scene::{
    ClientBuffers, ClientDmabuf, ClientFrame, ClientGpu, ClientMemory, ClientSurface, ClientTold, Frame, Rect,
};
use rune_gpu::{self as gpu, TextureFormat};
use rune_media_surface::NativeSurface;
use rune_media_surface::native_surface::linux::{
    DRM_FORMAT_ABGR8888, DRM_FORMAT_ARGB8888, DRM_FORMAT_XBGR8888, DRM_FORMAT_XRGB8888, Dmabuf, DmabufBuffer,
    DmabufPlane,
};

use super::desktop::fresh;
use super::{Later, RunePlatform};
use crate::gpu::FORMAT;
use crate::render::{ClientNews, ClientPicture, ClientPixels, Like};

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
    /// Its owner counts what we hold, and the GPU has its own.
    Pixels(ArcWeak<dyn AsRef<[u8]> + Send + Sync>),
    Gpu(Arc<DmabufBuffer>, Arc<Lease>),
}

/// The last picture, to draw again on another GPU.
struct Shown {
    commit: u64,
    serial: u64,
    size: (u32, u32),
    format: u32,
    memory: Memory,
}

#[derive(Default)]
struct Now {
    shown: Option<Shown>,
    /// Those of the owner's that there are still, and as we have them. The GPU knows them by ours.
    buffers: Vec<(ArcWeak<dyn ClientDmabuf>, Arc<DmabufBuffer>)>,
}

/// One surface of a client.
struct Place {
    id: u64,
    platform: Weak<RunePlatform>,
    told: Rc<dyn Fn(ClientTold)>,
    now: RefCell<Now>,
    /// The commits whose picture was drawn last, and told last.
    drawn: Cell<Option<u64>>,
    presented: Cell<Option<u64>>,
}

#[derive(Default)]
pub(crate) struct Clients {
    all: RefCell<BTreeMap<u64, Weak<Place>>>,
    /// `Offscreen::times_lost` when the GPU last had all their pictures.
    settled: Cell<u64>,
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
            now: RefCell::default(),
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
        p.clients.settle(&p);
        let Some(frame) = frame else {
            let before = std::mem::take(&mut *self.now.borrow_mut());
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
        // Without a GPU it waits for one.
        match p.draw.with(|painter| painter.set_client(self.id, picture)) {
            Ok(Err(why)) => self.refused(p, why),
            Ok(Ok(())) => p.windows().iter().for_each(|w| w.external_changed(self.id)),
            Err(why) => p.complain(&why),
        }
    }

    fn put(&self, p: &RunePlatform, frame: ClientFrame) -> Result<(), String> {
        let ClientFrame { commit, serial, size, format, memory } = frame;
        let (as_uploaded, opaque) = format_of(format).ok_or_else(|| format!("no pictures in format {format:#x}"))?;
        if size.0 == 0 || size.1 == 0 {
            return Err("an empty picture".into());
        }
        let mut now = self.now.borrow_mut();
        let Now { shown, buffers } = &mut *now;
        buffers.retain(|(theirs, _)| theirs.strong_count() > 0);
        let same = shown.as_ref().is_some_and(|s| s.serial == serial);
        let (memory, picture) = match memory {
            ClientMemory::Pixels { bytes, damage } => {
                let like = Like { size, format: as_uploaded, opaque };
                let damage = damage.filter(|d| d.len() <= PARTS);
                let damage = damage.map(|d| d.iter().map(|r| pixels_of(r, size)).collect());
                let kept = Memory::Pixels(Arc::downgrade(&bytes));
                let picture = match same {
                    true => ClientPicture::Again { changed: false },
                    false => ClientPicture::Pixels(ClientPixels { bytes, like, damage }),
                };
                (kept, picture)
            }
            ClientMemory::Gpu { buffer, lease } => {
                let ours = ours(p, buffers, &buffer, size, format)?;
                match shown.as_ref().map(|s| &s.memory) {
                    Some(Memory::Gpu(shown, held)) if Arc::ptr_eq(shown, &ours) => {
                        held.renew(lease);
                        (Memory::Gpu(ours, held.clone()), ClientPicture::Again { changed: !same })
                    }
                    _ => {
                        let lease = Lease::new(lease);
                        let picture = drawn_where_it_is(&ours, &lease)?;
                        (Memory::Gpu(ours, lease), picture)
                    }
                }
            }
        };
        let before = shown.replace(Shown { commit, serial, size, format, memory });
        drop(now);
        self.set(p, Some((commit, picture)));
        drop(before);
        Ok(())
    }

    /// Hands the last picture to a GPU that doesn't have it.
    fn put_again(&self, p: &RunePlatform) {
        let now = self.now.borrow();
        let picture = now.shown.as_ref().and_then(|s| {
            let picture = match &s.memory {
                Memory::Pixels(bytes) => {
                    let (format, opaque) = format_of(s.format)?;
                    let like = Like { size: s.size, format, opaque };
                    ClientPicture::Pixels(ClientPixels { bytes: bytes.upgrade()?, like, damage: None })
                }
                Memory::Gpu(ours, lease) => drawn_where_it_is(ours, lease).ok()?,
            };
            Some((s.commit, picture))
        });
        drop(now);
        if picture.is_none() {
            // The next is another then, whatever its number.
            self.now.borrow_mut().shown = None;
        }
        self.set(p, picture);
    }

    /// The one before stays, and the next counts as another one.
    fn refused(&self, p: &RunePlatform, why: String) {
        let before = self.now.borrow_mut().shown.take();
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
    }
}

/// The buffer as the importer knows it, which keeps what it made of it for as long as this is there.
fn ours(
    p: &RunePlatform,
    buffers: &mut Vec<(ArcWeak<dyn ClientDmabuf>, Arc<DmabufBuffer>)>,
    theirs: &Arc<dyn ClientDmabuf>,
    size: (u32, u32),
    format: u32,
) -> Result<Arc<DmabufBuffer>, String> {
    let known = buffers.iter().find(|(b, _)| std::ptr::addr_eq(b.as_ptr(), Arc::as_ptr(theirs)));
    if let Some((_, ours)) = known.filter(|(_, b)| b.size() == <[u32; 2]>::from(size) && b.fourcc() == format) {
        return Ok(ours.clone());
    }
    let modifier = theirs.modifier();
    let exporter = p.exporter().ok_or("the GPU doesn't share its memory")?;
    if !exporter.sampled().contains(&(format, modifier)) {
        return Err(format!("no pictures in format {format:#x} with layout {modifier:#x}"));
    }
    let planes = theirs.planes();
    if planes.len() > PLANES {
        return Err("it has too many planes".into());
    }
    let plane = |(file, offset, stride): (BorrowedFd<'_>, u32, u32)| {
        Ok(DmabufPlane { fd: file.try_clone_to_owned().map_err(|e| e.to_string())?, offset, stride, modifier })
    };
    let planes = planes.into_iter().map(plane).collect::<Result<_, String>>()?;
    let ours = Arc::new(DmabufBuffer::from_planes(planes, size.into(), format)?);
    buffers.retain(|(b, _)| !std::ptr::addr_eq(b.as_ptr(), Arc::as_ptr(theirs)));
    buffers.push((Arc::downgrade(theirs), ours.clone()));
    Ok(ours)
}

fn drawn_where_it_is(ours: &Arc<DmabufBuffer>, lease: &Arc<Lease>) -> Result<ClientPicture, String> {
    let (surface, lease) = (NativeSurface::new(), lease.clone());
    // Also dropped if it is never drawn.
    surface.push_dmabuf(Dmabuf::new(ours.clone()).on_read(move |_| drop(lease)), fresh())?;
    Ok(ClientPicture::Gpu(surface))
}

impl Clients {
    fn get(&self, id: u64) -> Option<Rc<Place>> {
        self.all.borrow().get(&id)?.upgrade()
    }

    /// Sees to it that a GPU which came in place of a lost one has all pictures.
    pub fn settle(&self, p: &RunePlatform) {
        // Whether it was lost shows only once it is used.
        if self.all.borrow().is_empty() || p.draw.with(|_| ()).is_err() || self.settled.get() == p.draw.times_lost() {
            return;
        }
        self.settled.set(p.draw.times_lost());
        // What was made of the lost one still has buffers.
        p.exporter();
        let all: Vec<_> = self.all.borrow().values().filter_map(Weak::upgrade).collect();
        all.iter().for_each(|place| place.put_again(p));
    }

    /// What a paint did with their pictures.
    pub fn hear(&self, p: &RunePlatform, news: Vec<ClientNews>) {
        for ClientNews { id, drawn, refused } in news {
            let Some(place) = self.get(id) else { continue };
            place.drawn.set(drawn.or(place.drawn.get()));
            if let Some(why) = refused {
                place.refused(p, why);
            }
        }
    }

    fn untold(&self, shown: &BTreeSet<u64>) -> Vec<Rc<Place>> {
        let all = self.all.borrow();
        let places = shown.iter().filter_map(|id| all.get(id)?.upgrade());
        places.filter(|place| place.drawn.get() > place.presented.get()).collect()
    }

    /// Whether one of these textures has a picture whose owner waits to hear that it was shown.
    pub fn wait_for(&self, shown: &BTreeSet<u64>) -> bool {
        !self.untold(shown).is_empty()
    }

    /// A frame with these textures went to a screen.
    pub fn presented(&self, p: &RunePlatform, shown: &BTreeSet<u64>) {
        for place in self.untold(shown) {
            place.presented.set(place.drawn.get());
            if let Some(commit) = place.drawn.get() {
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
    use super::*;

    #[test]
    fn damage_stays_within_the_picture() {
        let of = |x, y, w, h| pixels_of(&Rect::new(x, y, w, h), (100, 50));
        assert_eq!(of(1.5, 2.0, 3.0, 4.0), [1, 2, 4, 4]);
        assert_eq!(of(-10.0, 40.0, 1e300, 1e300), [0, 40, 100, 10]);
        assert_eq!(of(200.0, 60.0, 5.0, 5.0), [100, 50, 0, 0]);
        assert_eq!(of(10.0, 10.0, -5.0, f64::NAN), [10, 10, 0, 0]);
    }
}
