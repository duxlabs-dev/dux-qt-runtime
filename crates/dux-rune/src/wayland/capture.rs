//! Pictures of screens and windows. The compositor draws them into memory of our GPU, or else into shared memory that is
//! copied over.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::os::fd::{AsFd, OwnedFd};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use dux_scene::{Capture, CaptureEvent, CaptureSource, ToplevelList, Turn};
use rune_gpu as gpu;
use rune_media_surface::NativeSurface;
use rune_media_surface::native_surface::linux::{Dmabuf, DmabufBuffer};
use rune_wayland::protocol::{
    wl_buffer::WlBuffer,
    wl_output::WlOutput,
    wl_shm::{self, WlShm},
};
use rune_wayland::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1::{self, Flags, ZwpLinuxBufferParamsV1},
    zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1},
};
use rune_wayland::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child};
use rustix::fs::{MemfdFlags, ftruncate, memfd_create};

use super::RunePlatform;
use super::desktop::{Lazy, fresh};
use super::export::Exporter;
use super::link::{Link, State};
use super::protocols::{
    ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
    ext_image_capture_source_v1::ExtImageCaptureSourceV1,
    ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1, FailureReason},
    ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
    ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
    ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
    hyprland_toplevel_export_frame_v1::{self, HyprlandToplevelExportFrameV1},
    hyprland_toplevel_export_manager_v1::HyprlandToplevelExportManagerV1,
    zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1,
    zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};
use super::wake::Wake;
use crate::render::ExternalFrame;

/// One shows, one waits to be shown, and one is written.
const BUFFERS: usize = 3;

#[derive(Default)]
pub(crate) struct Captures {
    sessions: Lazy<ExtImageCopyCaptureManagerV1>,
    screens: Lazy<ExtOutputImageCaptureSourceManagerV1>,
    toplevels: Lazy<ExtForeignToplevelImageCaptureSourceManagerV1>,
    wlr: Lazy<ZwlrScreencopyManagerV1>,
    hyprland: Lazy<HyprlandToplevelExportManagerV1>,
    dmabuf: Lazy<ZwpLinuxDmabufV1>,
    /// The formats and layouts the compositor reads, for the protocol that names no layouts.
    layouts: RefCell<Vec<(u32, u64)>>,
    /// With `Offscreen::times_lost` when it was made.
    exporter: RefCell<Option<(u64, Option<Rc<Exporter>>)>>,
    all: RefCell<BTreeMap<u64, Rc<Shots>>>,
}

impl Captures {
    pub(super) fn forget_exporter(&self) {
        self.exporter.take();
    }

    fn get(&self, id: u64) -> Option<Rc<Shots>> {
        self.all.borrow().get(&id).cloned()
    }

    fn every(&self) -> Vec<Rc<Shots>> {
        self.all.borrow().values().cloned().collect()
    }

    /// The first version takes only Hyprland's own numbers.
    fn exports(&self, link: &Link) -> Option<&HyprlandToplevelExportManagerV1> {
        self.hyprland.get(link, 2).filter(|e| e.version() >= 2)
    }

    /// Goes on where all buffers were in use.
    pub fn resume(&self) {
        self.every().iter().for_each(|s| s.go());
    }

    pub fn screen_gone(&self, screen: u64) {
        let on_it = |s: &&Rc<Shots>| matches!(&s.way, Way::Wlr { screen: of, .. } if *of == screen);
        self.every().iter().filter(on_it).for_each(|s| s.stop());
    }

    pub fn toplevel_gone(&self, toplevel: u64) {
        let of_it = |s: &&Rc<Shots>| matches!(&s.way, Way::Hyprland { id, .. } if *id == toplevel);
        self.every().iter().filter(of_it).for_each(|s| s.stop());
    }
}

/// How frames are asked for.
enum Way {
    Session { source: ExtImageCaptureSourceV1, session: ExtImageCopyCaptureSessionV1 },
    Wlr { screen: u64, output: WlOutput, pointer: bool },
    Hyprland { id: u64, toplevel: ZwlrForeignToplevelHandleV1, pointer: bool },
}

enum Taking {
    Session(ExtImageCopyCaptureFrameV1),
    Wlr(ZwlrScreencopyFrameV1),
    Hyprland(HyprlandToplevelExportFrameV1),
}

impl Drop for Taking {
    fn drop(&mut self) {
        match self {
            Self::Session(f) => f.destroy(),
            Self::Wlr(f) => f.destroy(),
            Self::Hyprland(f) => f.destroy(),
        }
    }
}

/// What buffers have to be like.
#[derive(Default)]
struct Offer {
    size: (u32, u32),
    shared: Vec<wl_shm::Format>,
    on_gpu: Vec<(u32, u64)>,
    device: Option<u64>,
}

enum Memory {
    Gpu { buffer: Arc<DmabufBuffer>, layout: (u32, u64) },
    Shared { file: OwnedFd, format: wl_shm::Format },
}

struct Buffer {
    wl: WlBuffer,
    size: (u32, u32),
    memory: Memory,
    /// What changed since it was written: left, top, right, bottom.
    stale: Cell<Option<[i32; 4]>>,
    /// Our GPU may read it.
    busy: Arc<AtomicBool>,
}

impl Buffer {
    fn new(wl: WlBuffer, size: (u32, u32), memory: Memory) -> Rc<Self> {
        let stale = Cell::new(Some([0, 0, size.0 as i32, size.1 as i32]));
        Rc::new(Self { wl, size, memory, stale, busy: Arc::default() })
    }

    fn fits(&self, offer: &Offer) -> bool {
        self.size == offer.size
            && match &self.memory {
                Memory::Gpu { layout, .. } => offer.on_gpu.contains(layout),
                Memory::Shared { format, .. } => offer.shared.contains(format),
            }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.wl.destroy();
    }
}

/// Keeps a buffer from being written until our GPU has read it. Ends on any thread.
struct Lease(Arc<AtomicBool>, Arc<Wake>);

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
        self.1.wake();
    }
}

#[derive(Default)]
struct Now {
    offer: Offer,
    /// The offer is complete.
    settled: bool,
    /// The offer changed since the last capture began.
    changed: bool,
    /// The compositor refused a buffer that is as it asked. Only a new offer helps.
    stuck: bool,
    /// The GPU's memory was refused.
    copied_only: bool,
    wanted: bool,
    /// The memory that the compositor makes a buffer of, and its size.
    making: Option<(Memory, (u32, u32))>,
    frame: Option<Taking>,
    into: Option<Rc<Buffer>>,
    buffers: Vec<Rc<Buffer>>,
    /// Of the frame that is being taken.
    transform: u32,
    damage: Option<[i32; 4]>,
    taken: u64,
    texture: Option<gpu::Texture>,
    /// `Offscreen::times_lost` when that was made, or last shown.
    shown: u64,
}

/// What one capture takes.
struct Shots {
    id: u64,
    platform: Weak<RunePlatform>,
    way: Way,
    heard: Rc<dyn Fn(CaptureEvent)>,
    surface: NativeSurface,
    now: RefCell<Now>,
}

/// Says which capture an object belongs to.
pub(crate) struct Of(u64);

struct Handle {
    id: u64,
    platform: Weak<RunePlatform>,
}

impl Capture for Handle {
    fn texture(&self) -> u64 {
        self.id
    }

    fn next(&self) {
        if let Some(s) = self.platform.upgrade().and_then(|p| p.desk.captures.get(self.id)) {
            let begun = s.now.borrow().into.is_some();
            if !begun {
                s.now.borrow_mut().wanted = true;
                s.go();
            }
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let Some(p) = self.platform.upgrade() else { return };
        let gone = p.desk.captures.all.borrow_mut().remove(&self.id);
        if gone.is_some_and(|s| s.now.borrow().taken > 0)
            && let Err(e) = p.set_external(self.id, None)
        {
            p.complain(&e);
        }
    }
}

impl Drop for Shots {
    fn drop(&mut self) {
        let now = self.now.get_mut();
        now.frame.take();
        if let Way::Session { source, session } = &self.way {
            session.destroy();
            source.destroy();
        }
    }
}

impl RunePlatform {
    pub(super) fn captures_from(&self, list: ToplevelList) -> bool {
        let caps = &self.desk.captures;
        let Some(link) = self.link() else { return false };
        match list {
            ToplevelList::Managed => caps.exports(&link).is_some(),
            ToplevelList::Listed => caps.sessions.get(&link, 1).is_some() && caps.toplevels.get(&link, 1).is_some(),
        }
    }

    pub(super) fn take_shots(
        &self,
        source: CaptureSource,
        pointer: bool,
        heard: Rc<dyn Fn(CaptureEvent)>,
    ) -> Option<Rc<dyn Capture>> {
        let (link, caps) = (self.link()?, &self.desk.captures);
        let id = fresh();
        let way = match source {
            CaptureSource::Screen(screen) => {
                let output = self.output(Some(screen))?;
                let from = caps.screens.get(&link, 1).filter(|_| caps.sessions.get(&link, 1).is_some());
                if let Some(from) = from {
                    self.session(&link, from.create_source(&output, &link.qh, ()), pointer, id)?
                } else {
                    caps.wlr.get(&link, 3)?;
                    Way::Wlr { screen, output, pointer }
                }
            }
            CaptureSource::Toplevel(top) if let Some(toplevel) = self.desk.toplevels.managed(top) => {
                caps.exports(&link)?;
                Way::Hyprland { id: top, toplevel, pointer }
            }
            CaptureSource::Toplevel(top) => {
                let handle = self.desk.toplevels.listed(top)?;
                caps.sessions.get(&link, 1)?;
                let from = caps.toplevels.get(&link, 1)?;
                self.session(&link, from.create_source(&handle, &link.qh, ()), pointer, id)?
            }
        };
        // Ahead of the first frame, so that its layouts are known by then.
        caps.dmabuf.get(&link, 3);
        let shots =
            Shots { id, platform: self.me.clone(), way, heard, surface: NativeSurface::new(), now: RefCell::default() };
        caps.all.borrow_mut().insert(id, Rc::new(shots));
        Some(Rc::new(Handle { id, platform: self.me.clone() }))
    }

    fn session(&self, link: &Link, source: ExtImageCaptureSourceV1, pointer: bool, id: u64) -> Option<Way> {
        let options = if pointer { Options::PaintCursors } else { Options::empty() };
        let session = self.desk.captures.sessions.known()?.create_session(&source, options, &link.qh, Of(id));
        Some(Way::Session { source, session })
    }

    /// Has the compositor say what it reads, for a [`Self::share_picture`] later.
    pub(super) fn ask_layouts(&self, link: &Link) {
        self.desk.captures.dmabuf.get(link, 3);
    }

    /// Has `draw` make a picture that the compositor can show, and the compositor a buffer of that. It answers to `of`.
    /// `None` where it has another GPU, or the drivers have no layout in common.
    pub(super) fn share_picture(
        &self,
        link: &Link,
        size: (u32, u32),
        opaque: bool,
        of: super::window::Of,
        draw: impl FnOnce(&gpu::Texture, &mut dyn FnMut(&mut gpu::CommandEncoder)),
    ) -> Option<Result<(), String>> {
        let (dmabuf, exporter) = self.sharing()?;
        let made = exporter.picture(size, opaque, &self.desk.captures.layouts.borrow(), draw)?;
        Some(made.map(|(format, shared)| {
            let params = dmabuf.create_params(&link.qh, of);
            shared.add_to(&params);
            params.create(size.0 as i32, size.1 as i32, format, Flags::empty());
        }))
    }

    /// As [`Self::share_picture`], with a buffer to commit in the same turn.
    pub(super) fn share_picture_now(
        &self,
        link: &Link,
        size: (u32, u32),
        opaque: bool,
        of: super::window::Of,
        draw: impl FnOnce(&gpu::Texture, &mut dyn FnMut(&mut gpu::CommandEncoder)),
    ) -> Option<Result<WlBuffer, String>> {
        let (dmabuf, exporter) = self.sharing()?;
        let made = exporter.picture(size, opaque, &self.desk.captures.layouts.borrow(), draw)?;
        Some(made.map(|(format, shared)| {
            let params = dmabuf.create_params(&link.qh, of);
            shared.add_to(&params);
            let buffer = params.create_immed(size.0 as i32, size.1 as i32, format, Flags::empty(), &link.qh, ());
            params.destroy();
            buffer
        }))
    }

    pub(super) fn can_share_pictures(&self, opaque: bool) -> bool {
        self.sharing().is_some_and(|(_, e)| e.can_picture(opaque, &self.desk.captures.layouts.borrow()))
    }

    fn sharing(&self) -> Option<(&ZwpLinuxDmabufV1, Rc<Exporter>)> {
        let (dmabuf, exporter) = self.desk.captures.dmabuf.known().zip(self.exporter())?;
        exporter.is_the_compositors.then_some((dmabuf, exporter))
    }

    pub(super) fn exporter(&self) -> Option<Rc<Exporter>> {
        let (adapter, device) = self.draw.with(|p| (p.gpu.adapter.clone(), p.gpu.device.clone())).ok()?;
        let lost = self.draw.times_lost();
        let mut slot = self.desk.captures.exporter.borrow_mut();
        let current = slot.take().filter(|(made, _)| *made == lost);
        slot.insert(current.unwrap_or_else(|| (lost, Exporter::new(&adapter, &device).map(Rc::new)))).1.clone()
    }
}

impl Shots {
    /// Takes the next step towards a wanted frame, if there is one to take.
    fn go(&self) {
        let Some(p) = self.platform.upgrade() else { return };
        let Some(link) = p.link() else { return };
        let mut now = self.now.borrow_mut();
        if !now.wanted || now.stuck || now.into.is_some() || now.making.is_some() {
            return;
        }
        if !matches!(self.way, Way::Session { .. }) && now.frame.is_none() {
            let Some(frame) = self.begin(&p, &link) else { return };
            now.frame = Some(frame);
            now.offer = Offer::default();
            now.settled = false;
        }
        if !now.settled {
            return;
        }
        let free = {
            let Now { offer, buffers, .. } = &mut *now;
            buffers.retain(|b| b.fits(offer));
            buffers.iter().find(|b| !b.busy.load(Ordering::Acquire)).cloned()
        };
        if let Some(buffer) = free {
            self.take(&link, &mut now, buffer);
        } else if now.buffers.len() < BUFFERS && !self.make_on_gpu(&p, &link, &mut now) {
            match share(&link, &now.offer) {
                Ok(buffer) => {
                    now.buffers.push(buffer.clone());
                    self.take(&link, &mut now, buffer);
                }
                Err(e) => {
                    now.stuck = true;
                    p.complain(&format!("cannot capture: {e}"));
                }
            }
        }
    }

    /// The protocols without a session tell with each frame what its buffer has to be like.
    fn begin(&self, p: &RunePlatform, link: &Link) -> Option<Taking> {
        let caps = &p.desk.captures;
        match &self.way {
            Way::Session { .. } => None,
            Way::Wlr { output, pointer, .. } => {
                let frame = caps.wlr.known()?.capture_output((*pointer).into(), output, &link.qh, Of(self.id));
                Some(Taking::Wlr(frame))
            }
            Way::Hyprland { toplevel, pointer, .. } => {
                let (exports, pointer) = (caps.hyprland.known()?, (*pointer).into());
                let frame = exports.capture_toplevel_with_wlr_toplevel_handle(pointer, toplevel, &link.qh, Of(self.id));
                Some(Taking::Hyprland(frame))
            }
        }
    }

    /// Has the compositor look at a new buffer. It answers with [`Self::made`].
    fn make_on_gpu(&self, p: &RunePlatform, link: &Link, now: &mut Now) -> bool {
        if now.copied_only || now.offer.on_gpu.is_empty() {
            return false;
        }
        let Some((dmabuf, exporter)) = p.desk.captures.dmabuf.known().zip(p.exporter()) else { return false };
        let is_ours = now.offer.device.map_or(exporter.is_the_compositors, |d| exporter.is_on(d));
        if !is_ours {
            return false;
        }
        let Some((format, modifiers)) = exporter.choose(&now.offer.on_gpu) else { return false };
        let size = now.offer.size;
        let made = match exporter.allocate(size, (format, &modifiers)) {
            Ok(made) => made,
            Err(e) => {
                p.complain(&format!("captures are copied: {e}"));
                now.copied_only = true;
                return false;
            }
        };
        let params = dmabuf.create_params(&link.qh, Of(self.id));
        made.shared.add_to(&params);
        params.create(size.0 as i32, size.1 as i32, format, Flags::empty());
        let memory = Memory::Gpu { buffer: made.buffer, layout: (format, made.shared.modifier) };
        now.making = Some((memory, size));
        true
    }

    /// The compositor's answer to [`Self::make_on_gpu`].
    fn made(&self, wl: Option<WlBuffer>) {
        {
            let mut now = self.now.borrow_mut();
            let Some((memory, size)) = now.making.take() else { return };
            match wl {
                Some(wl) => now.buffers.push(Buffer::new(wl, size, memory)),
                None => now.copied_only = true,
            }
        }
        self.go();
    }

    fn take(&self, link: &Link, now: &mut Now, buffer: Rc<Buffer>) {
        match (&self.way, &now.frame) {
            (Way::Session { session, .. }, _) => {
                let frame = session.create_frame(&link.qh, Of(self.id));
                frame.attach_buffer(&buffer.wl);
                if let Some([x, y, right, bottom]) = buffer.stale.get() {
                    frame.damage_buffer(x, y, right - x, bottom - y);
                }
                frame.capture();
                now.frame = Some(Taking::Session(frame));
            }
            // Only the first is wanted whether anything changed or not.
            (_, Some(Taking::Wlr(f))) if now.taken > 0 && f.version() >= 2 => f.copy_with_damage(&buffer.wl),
            (_, Some(Taking::Wlr(f))) => f.copy(&buffer.wl),
            (_, Some(Taking::Hyprland(f))) => f.copy(&buffer.wl, (now.taken == 0).into()),
            _ => return,
        }
        (now.wanted, now.changed) = (false, false);
        (now.damage, now.transform) = (None, 0);
        now.into = Some(buffer);
    }

    /// Takes in what buffers have to be like, from the first event that says something new.
    fn describe(&self, f: impl FnOnce(&mut Offer)) {
        let mut now = self.now.borrow_mut();
        if now.settled && matches!(self.way, Way::Session { .. }) {
            now.offer = Offer::default();
            (now.settled, now.changed) = (false, true);
        }
        f(&mut now.offer);
    }

    fn described(&self) {
        {
            let mut now = self.now.borrow_mut();
            (now.settled, now.stuck) = (true, false);
        }
        self.go();
    }

    fn damaged(&self, x: i32, y: i32, w: i32, h: i32) {
        let mut now = self.now.borrow_mut();
        now.damage = join(now.damage, Some([x, y, x + w, y + h]));
    }

    fn ready(&self) {
        let Some(p) = self.platform.upgrade() else { return };
        let (buffer, first, transform) = {
            let mut now = self.now.borrow_mut();
            now.frame = None;
            let Some(buffer) = now.into.take() else { return };
            for b in now.buffers.iter().filter(|b| !Rc::ptr_eq(b, &buffer)) {
                b.stale.set(join(b.stale.get(), now.damage));
            }
            buffer.stale.set(None);
            now.taken += 1;
            // Whether the GPU was lost shows only once it is used.
            let lost = p.draw.with(|_| p.draw.times_lost()).unwrap_or_default();
            let anew = std::mem::replace(&mut now.shown, lost) != lost;
            if anew {
                now.texture = None;
            }
            (buffer, anew || now.taken == 1, now.transform)
        };
        let shown = match &buffer.memory {
            Memory::Gpu { buffer: memory, .. } => self.show(&p, memory.clone(), &buffer.busy, first),
            Memory::Shared { file, format } => self.copy(&p, file, *format, buffer.size),
        };
        if let Err(e) = shown {
            p.complain(&format!("cannot show a capture: {e}"));
            self.fail();
            return;
        }
        p.windows().iter().for_each(|w| w.external_changed(self.id));
        (self.heard)(CaptureEvent::Frame { size: buffer.size, turn: turn(transform) });
    }

    fn show(
        &self,
        p: &RunePlatform,
        buffer: Arc<DmabufBuffer>,
        busy: &Arc<AtomicBool>,
        first: bool,
    ) -> Result<(), String> {
        busy.store(true, Ordering::Release);
        let lease = Lease(busy.clone(), p.wake.clone());
        let frame = Dmabuf::new(buffer).on_read(move |_| drop(lease));
        self.surface.push_dmabuf(frame, self.now.borrow().taken)?;
        // Also after a frame that was copied.
        if first || self.now.borrow_mut().texture.take().is_some() {
            p.set_external(self.id, Some(ExternalFrame::Surface(self.surface.clone())))?;
        }
        Ok(())
    }

    fn copy(
        &self,
        p: &RunePlatform,
        file: &OwnedFd,
        format: wl_shm::Format,
        (width, height): (u32, u32),
    ) -> Result<(), String> {
        let mut bytes = vec![0; width as usize * height as usize * bytes_of(format)];
        let mut done = 0;
        while done < bytes.len() {
            match rustix::io::pread(file, &mut bytes[done..], done as u64) {
                Ok(0) => return Err("its memory shrank".into()),
                Ok(n) => done += n,
                Err(e) => return Err(e.to_string()),
            }
        }
        use wl_shm::Format as F;
        match format {
            F::Xrgb8888 | F::Xbgr8888 => bytes.as_chunks_mut::<4>().0.iter_mut().for_each(|px| px[3] = 255),
            F::Rgb888 | F::Bgr888 => {
                bytes = bytes.as_chunks::<3>().0.iter().flat_map(|&[a, b, c]| [a, b, c, 255]).collect();
            }
            _ => {}
        }
        let red_last = matches!(format, F::Xrgb8888 | F::Argb8888 | F::Rgb888);
        let format = if red_last { gpu::TextureFormat::Bgra8Unorm } else { gpu::TextureFormat::Rgba8Unorm };
        let g = p.draw.with(|painter| {
            // A held frame draws the texture that is written to.
            painter.send();
            painter.gpu.clone()
        })?;
        let size = gpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let old = self.now.borrow_mut().texture.take();
        let same = old.filter(|t| (t.width(), t.height(), t.format()) == (width, height, format));
        let texture = same.unwrap_or_else(|| {
            g.device.create_texture(&gpu::TextureDescriptor {
                label: Some("capture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format,
                usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        });
        let layout = gpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None };
        g.queue.write_texture(texture.as_image_copy(), &bytes, layout, size);
        // Its copy in memory goes with the next submission, which may have nothing else to draw.
        g.wrote.set(true);
        self.now.borrow_mut().texture = Some(texture.clone());
        p.set_external(self.id, Some(ExternalFrame::Texture(texture)))
    }

    /// The compositor could not take a frame. Without the GPU's memory it may.
    fn fail(&self) {
        let again = {
            let mut now = self.now.borrow_mut();
            now.frame = None;
            now.into = None;
            now.buffers.clear();
            now.wanted = !now.copied_only && !now.offer.on_gpu.is_empty() && !now.offer.shared.is_empty();
            now.copied_only = true;
            now.wanted
        };
        if again { self.go() } else { self.stop() }
    }

    /// The buffer isn't as it has to be any more.
    fn misfit(&self) {
        {
            let mut now = self.now.borrow_mut();
            now.frame = None;
            now.into = None;
            now.buffers.clear();
            now.wanted = true;
            now.stuck = now.settled && !now.changed;
        }
        self.go();
    }

    fn stop(&self) {
        {
            let mut now = self.now.borrow_mut();
            now.frame = None;
            now.into = None;
            (now.wanted, now.stuck) = (false, true);
        }
        (self.heard)(CaptureEvent::Stopped);
    }
}

/// Of a pixel in a format that [`share`] takes.
fn bytes_of(format: wl_shm::Format) -> usize {
    if matches!(format, wl_shm::Format::Rgb888 | wl_shm::Format::Bgr888) { 3 } else { 4 }
}

fn share(link: &Link, offer: &Offer) -> Result<Rc<Buffer>, String> {
    use wl_shm::Format as F;
    let shm: &WlShm = link.shm.as_ref().ok_or("the compositor has no shared memory")?;
    // On NVIDIA's GPU sway has only one with three bytes.
    let takes = [F::Argb8888, F::Abgr8888, F::Xrgb8888, F::Xbgr8888, F::Rgb888, F::Bgr888];
    let format = takes.into_iter().find(|f| offer.shared.contains(f)).ok_or("it is in a format we don't know")?;
    let (w, h) = (offer.size.0 as i32, offer.size.1 as i32);
    let row = w.checked_mul(bytes_of(format) as i32).ok_or("it has no size")?;
    let bytes = row.checked_mul(h).filter(|n| *n > 0).ok_or("it has no size")?;
    let fault = |e: rustix::io::Errno| e.to_string();
    let file = memfd_create("dux-capture", MemfdFlags::CLOEXEC).map_err(fault)?;
    ftruncate(&file, bytes as u64).map_err(fault)?;
    let pool = shm.create_pool(file.as_fd(), bytes, &link.qh, ());
    let wl = pool.create_buffer(0, w, h, row, format, &link.qh, ());
    pool.destroy();
    Ok(Buffer::new(wl, offer.size, Memory::Shared { file, format }))
}

fn join(a: Option<[i32; 4]>, b: Option<[i32; 4]>) -> Option<[i32; 4]> {
    let (Some(a), Some(b)) = (a, b) else { return a.or(b) };
    Some([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// By the numbers of `wl_output.transform`.
fn turn(transform: u32) -> Turn {
    Turn { quarters: (transform & 3) as u8, mirrored: transform & 4 != 0 }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, Of> for State {
    fn event(
        state: &mut Self,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_session_v1::Event as E;
        let Some(s) = state.platform.desk.captures.get(of.0) else { return };
        match event {
            E::BufferSize { width, height } => s.describe(|o| o.size = (width, height)),
            E::ShmFormat { format: WEnum::Value(f) } => s.describe(|o| o.shared.push(f)),
            E::DmabufDevice { device } => {
                let device = device.try_into().map(u64::from_ne_bytes).ok();
                s.describe(|o| o.device = device);
            }
            E::DmabufFormat { format, modifiers } => s.describe(|o| {
                let all = modifiers.as_chunks::<8>().0.iter().map(|m| (format, u64::from_ne_bytes(*m)));
                o.on_gpu.extend(all);
            }),
            E::Done => s.described(),
            E::Stopped => s.stop(),
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, Of> for State {
    fn event(
        state: &mut Self,
        _: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_frame_v1::Event as E;
        let Some(s) = state.platform.desk.captures.get(of.0) else { return };
        match event {
            E::Transform { transform: WEnum::Value(t) } => s.now.borrow_mut().transform = t as u32,
            E::Damage { x, y, width, height } => s.damaged(x, y, width, height),
            E::Ready => s.ready(),
            E::Failed { reason: WEnum::Value(FailureReason::BufferConstraints) } => s.misfit(),
            // The session says so itself.
            E::Failed { reason: WEnum::Value(FailureReason::Stopped) } => {}
            E::Failed { .. } => s.fail(),
            _ => {}
        }
    }
}

/// `wl_output.transform`'s flipped_180: upside down.
const UPSIDE_DOWN: u32 = 6;

impl Dispatch<HyprlandToplevelExportFrameV1, Of> for State {
    fn event(
        state: &mut Self,
        _: &HyprlandToplevelExportFrameV1,
        event: hyprland_toplevel_export_frame_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use hyprland_toplevel_export_frame_v1::{Event as E, Flags};
        let caps = &state.platform.desk.captures;
        let Some(s) = caps.get(of.0) else { return };
        match event {
            E::Buffer { format: WEnum::Value(f), width, height, .. } => {
                s.describe(|o| (o.size, o.shared) = ((width, height), vec![f]));
            }
            E::LinuxDmabuf { format, width, height } => s.describe(|o| {
                o.size = (width, height);
                o.on_gpu.extend(caps.layouts.borrow().iter().filter(|l| l.0 == format));
            }),
            E::BufferDone => s.described(),
            E::Flags { flags: WEnum::Value(f) } if f.contains(Flags::YInvert) => {
                s.now.borrow_mut().transform = UPSIDE_DOWN;
            }
            E::Ready { .. } => s.ready(),
            E::Failed => s.fail(),
            _ => {}
        }
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, Of> for State {
    fn event(
        state: &mut Self,
        frame: &ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_screencopy_frame_v1::{Event as E, Flags};
        let caps = &state.platform.desk.captures;
        let Some(s) = caps.get(of.0) else { return };
        match event {
            E::Buffer { format: WEnum::Value(f), width, height, .. } => {
                s.describe(|o| (o.size, o.shared) = ((width, height), vec![f]));
                if frame.version() < 3 {
                    s.described();
                }
            }
            E::LinuxDmabuf { format, width, height } => s.describe(|o| {
                o.size = (width, height);
                o.on_gpu.extend(caps.layouts.borrow().iter().filter(|l| l.0 == format));
            }),
            E::BufferDone => s.described(),
            E::Flags { flags: WEnum::Value(f) } if f.contains(Flags::YInvert) => {
                s.now.borrow_mut().transform ^= UPSIDE_DOWN;
            }
            E::Ready { .. } => {
                if let Way::Wlr { screen, .. } = &s.way {
                    s.now.borrow_mut().transform ^= state.platform.transform(*screen);
                }
                s.ready();
            }
            E::Failed => s.fail(),
            _ => {}
        }
    }
}

impl Dispatch<ZwpLinuxBufferParamsV1, Of> for State {
    fn event(
        state: &mut Self,
        params: &ZwpLinuxBufferParamsV1,
        event: zwp_linux_buffer_params_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_linux_buffer_params_v1::Event as E;
        // Not before its answer: libwayland passes over the buffer that comes with it, and the next object the compositor
        // makes has a number it doesn't expect. That ends the connection.
        params.destroy();
        let s = state.platform.desk.captures.get(of.0);
        match (event, s) {
            (E::Created { buffer }, Some(s)) => s.made(Some(buffer)),
            (E::Created { buffer }, None) => buffer.destroy(),
            (E::Failed, Some(s)) => s.made(None),
            _ => {}
        }
    }

    event_created_child!(State, ZwpLinuxBufferParamsV1, [
        zwp_linux_buffer_params_v1::EVT_CREATED_OPCODE => (WlBuffer, ()),
    ]);
}

impl Dispatch<ZwpLinuxBufferParamsV1, super::window::Of> for State {
    fn event(
        state: &mut Self,
        params: &ZwpLinuxBufferParamsV1,
        event: zwp_linux_buffer_params_v1::Event,
        of: &super::window::Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_linux_buffer_params_v1::Event as E;
        params.destroy();
        let w = state.platform.alive(of);
        match (event, w) {
            (E::Created { buffer }, Some(w)) => w.pictured(Some(buffer)),
            (E::Created { buffer }, None) => buffer.destroy(),
            (E::Failed, Some(w)) => w.pictured(None),
            _ => {}
        }
    }

    event_created_child!(State, ZwpLinuxBufferParamsV1, [
        zwp_linux_buffer_params_v1::EVT_CREATED_OPCODE => (WlBuffer, ()),
    ]);
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpLinuxDmabufV1,
        event: zwp_linux_dmabuf_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_linux_dmabuf_v1::Event::Modifier { format, modifier_hi, modifier_lo } = event {
            let modifier = u64::from(modifier_hi) << 32 | u64::from(modifier_lo);
            state.platform.desk.captures.layouts.borrow_mut().push((format, modifier));
        }
    }
}

delegate_noop!(State: ignore ExtImageCopyCaptureManagerV1);
delegate_noop!(State: ignore ExtImageCaptureSourceV1);
delegate_noop!(State: ignore ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(State: ignore ExtForeignToplevelImageCaptureSourceManagerV1);
delegate_noop!(State: ignore ZwlrScreencopyManagerV1);
delegate_noop!(State: ignore HyprlandToplevelExportManagerV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_changed_adds_up() {
        assert_eq!(join(None, None), None);
        assert_eq!(join(None, Some([1, 2, 3, 4])), Some([1, 2, 3, 4]));
        assert_eq!(join(Some([1, 2, 3, 4]), Some([0, 3, 2, 9])), Some([0, 2, 3, 9]));
    }

    #[test]
    fn transforms_have_their_numbers() {
        assert_eq!(turn(1), Turn { quarters: 1, mirrored: false });
        assert_eq!(turn(6), Turn { quarters: 2, mirrored: true });
    }
}
