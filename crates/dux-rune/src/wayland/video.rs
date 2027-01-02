//! Pictures of a video, copied on the GPU from the memory that the decoder wrote them to. A decoder has few buffers, and
//! gets each back within a frame that way. Those of one without a GPU come by way of [`crate::render::memory`].

use std::any::Any;
use std::cell::{Cell, RefCell, RefMut};
use std::os::fd::{AsFd, OwnedFd};
use std::rc::Weak;
use std::sync::Arc;

use dux_scene::{Dmabuf, DmabufPlane, VideoMemory, VideoSurface};
use rune_gpu as gpu;
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use super::desktop::fresh;
use super::export::Exporter;
use super::{RunePlatform, Wake};
use crate::render::memory::{Filled, Mark, Memory, Shown, extent, texture};
use crate::render::planes::{Depth, Planes, planes_of};

/// A decoder's buffers take turns, and one that is known isn't imported anew. No codec needs more of them.
const BUFFERS: usize = 24;
/// Longer than any decoder takes for a picture it has already handed out.
const READY: Timespec = Timespec { tv_sec: 0, tv_nsec: 50_000_000 };

pub(super) struct Video {
    id: u64,
    platform: Weak<RunePlatform>,
    pictures: RefCell<Pictures>,
    /// How many GPUs were lost before the one that it is on. `None` before the first picture.
    on: Cell<Option<u64>>,
}

#[derive(Default)]
struct Pictures {
    /// The latest last.
    buffers: Vec<(Key, [gpu::Texture; 2])>,
    /// What is drawn.
    copy: Option<[gpu::Texture; 2]>,
    /// For those that come from ordinary memory, and what is drawn of them. The decoder has it, and keeps it when the GPU is
    /// let go of because nothing draws.
    memory: std::sync::Weak<Memory>,
    mark: Mark,
    shown: Shown,
}

/// What makes two pictures be in the same memory: the file's own number, and what of it they take.
#[derive(PartialEq)]
struct Key {
    size: (u32, u32),
    depth: Depth,
    modifier: u64,
    planes: [(u64, u32, u32); 2],
}

/// Lets go of a picture, and has the loop see that: a decoder may wait for it.
struct Lease(Option<Box<dyn Send>>, Option<Arc<Wake>>);

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.take();
        if let Some(wake) = &self.1 {
            wake.wake();
        }
    }
}

fn is_written(file: &OwnedFd) -> bool {
    let mut files = [PollFd::new(file, PollFlags::IN)];
    poll(&mut files, Some(&READY)).is_ok_and(|n| n > 0)
}

impl Pictures {
    /// All but the memory for the next ones.
    fn forget(&mut self) {
        (self.buffers, self.copy, self.shown) = Default::default();
    }

    /// Copies the picture. Gives what to draw, and what makes RGB of it.
    fn take(
        &mut self,
        from: &Exporter,
        (device, queue): (&gpu::Device, &gpu::Queue),
        picture: Dmabuf,
        wake: Option<Arc<Wake>>,
    ) -> Result<([gpu::Texture; 2], Planes), String> {
        let Dmabuf { size, ten_bits, modifier, planes: files, matrix, full_range, hdr, device: on, lease } = picture;
        let depth = if ten_bits { Depth::Ten } else { Depth::Eight };
        if !from.for_video(depth).contains(&modifier) {
            return Err(format!("no pictures in layout {modifier:#x}"));
        }
        if on.is_some_and(|d| !from.is_on(d)) {
            return Err("they are on another GPU".into());
        }
        if size.0 == 0 || size.1 == 0 || size.0.max(size.1) > device.limits().max_texture_dimension_2d {
            return Err(format!("no pictures of {} by {}", size.0, size.1));
        }
        let colours = Planes { hdr, ..planes_of(depth, full_range, matrix) };
        let [luma, chroma] = depth.formats();
        let of = [(luma, size), (chroma, (size.0.div_ceil(2), size.1.div_ceil(2)))];

        let file = |p: &DmabufPlane| rustix::fs::fstat(p.file.as_fd()).map(|s| (s.st_ino, p.offset, p.stride));
        let of_files = |e: rustix::io::Errno| e.to_string();
        let numbers = [file(&files[0]).map_err(of_files)?, file(&files[1]).map_err(of_files)?];
        let key = Key { size, depth, modifier, planes: numbers };
        let known = self.buffers.iter().position(|(k, _)| *k == key).map(|i| self.buffers.remove(i).1);
        let theirs = match known {
            Some(planes) => planes,
            None => {
                let [luma, chroma] = [0, 1].map(|i| {
                    let (p, (format, size)) = (&files[i], of[i]);
                    from.plane(&p.file, (p.offset, p.stride, modifier), size, format)
                });
                [luma?, chroma?]
            }
        };
        if !files.iter().all(|p| is_written(&p.file)) {
            return Err("a decoder doesn't finish".into());
        }

        let ours = self
            .copy
            .take()
            .filter(|c| (c[0].width(), c[0].height(), c[0].format()) == (size.0, size.1, luma))
            .unwrap_or_else(|| of.map(|(format, size)| texture(device, size, format)));
        let mut encoder = device.create_command_encoder(&Default::default());
        from.read(theirs.each_ref(), &mut encoder, |encoder| {
            for ((from, to), (_, size)) in theirs.iter().zip(&ours).zip(of) {
                encoder.copy_texture_to_texture(from.as_image_copy(), to.as_image_copy(), extent(size));
            }
        });
        queue.submit([encoder.finish()]);
        let lease = Lease(Some(lease), wake);
        queue.on_submitted_work_done(move || drop((lease, files)));

        if self.buffers.len() == BUFFERS {
            self.buffers.remove(0);
        }
        self.buffers.push((key, theirs));
        self.copy = Some(ours.clone());
        Ok((ours, colours))
    }
}

impl Video {
    pub fn new(platform: Weak<RunePlatform>) -> Self {
        Self { id: fresh(), platform, pictures: RefCell::default(), on: Cell::new(None) }
    }

    /// With nothing left that is on a GPU which was lost.
    fn pictures(&self, p: &RunePlatform) -> RefMut<'_, Pictures> {
        let (lost, mut pictures) = (p.draw.times_lost(), self.pictures.borrow_mut());
        if self.on.replace(Some(lost)) != Some(lost) {
            if pictures.memory.upgrade().is_some_and(|m| !m.has_gpu()) {
                pictures.forget();
            } else {
                *pictures = Pictures::default();
            }
        }
        pictures
    }

    fn layouts_of(&self, depth: Depth) -> Vec<u64> {
        self.platform.upgrade().and_then(|p| p.exporter()).map(|e| e.for_video(depth).to_vec()).unwrap_or_default()
    }

    fn put(&self, p: &RunePlatform, picture: Box<dyn Any>) -> Result<(), String> {
        let (device, queue) = p.draw.with(|painter| {
            // The next picture goes into the textures that a held frame draws.
            painter.send();
            (painter.gpu.device.clone(), painter.gpu.queue.clone())
        })?;
        let (mut pictures, on) = (self.pictures(p), (&device, &queue));
        let (textures, colours) = match picture.downcast::<Dmabuf>() {
            Ok(picture) => {
                let from = p.exporter().ok_or("the GPU doesn't share its memory")?;
                pictures.shown = Shown::default();
                pictures.take(&from, on, *picture, Some(p.wake.clone()))?
            }
            Err(other) => {
                let picture = other.downcast::<Filled>().map_err(|_| "it isn't a picture")?;
                (pictures.buffers, pictures.copy) = Default::default();
                if !pictures.mark.is_on(&picture) {
                    return Err("it was for another GPU".into());
                }
                pictures.shown.put(on, *picture)?
            }
        };
        p.draw.with(|painter| painter.set_planes(self.id, textures.each_ref(), colours))?;
        p.windows().iter().for_each(|w| w.external_changed(self.id));
        Ok(())
    }
}

impl VideoSurface for Video {
    fn texture(&self) -> u64 {
        self.id
    }

    fn show(&self, picture: Box<dyn Any>) -> bool {
        let Some(p) = self.platform.upgrade() else { return false };
        let shown = self.put(&p, picture);
        if let Err(why) = &shown {
            p.complain(&format!("a video goes through the processor: {why}"));
        }
        shown.is_ok()
    }

    fn clear(&self) {
        self.pictures.borrow_mut().forget();
        self.take_away()
    }

    fn layouts(&self) -> Vec<u64> {
        self.layouts_of(Depth::Eight)
    }

    fn ten_bit_layouts(&self) -> Vec<u64> {
        self.layouts_of(Depth::Ten)
    }

    fn memory(&self) -> Option<Arc<dyn VideoMemory>> {
        let p = self.platform.upgrade()?;
        let device = p.draw.with(|painter| painter.gpu.device.clone()).ok()?;
        let mut pictures = self.pictures(&p);
        if let Some(memory) = pictures.memory.upgrade() {
            return Some(memory);
        }
        let memory = Arc::new(Memory::new(&device));
        (pictures.memory, pictures.mark) = (Arc::downgrade(&memory), memory.mark());
        p.videos.borrow_mut().push(pictures.memory.clone());
        Some(memory)
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        self.take_away()
    }
}

impl Video {
    /// Has nothing drawn for it, if its GPU is still there.
    fn take_away(&self) {
        if let Some(p) = self.platform.upgrade()
            && p.draw.has_gpu()
            && self.on.get() == Some(p.draw.times_lost())
            && let Err(e) = p.set_external(self.id, None)
        {
            p.complain(&e);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::super::export::Shared;
    use super::*;
    use crate::Offscreen;
    use crate::gpu::{PATIENCE, finish};
    use dux_scene::*;
    use rune_media_surface::native_surface::linux::{DRM_FORMAT_ARGB8888, DRM_FORMAT_MOD_LINEAR};

    const SIZE: (u32, u32) = (64, 32);

    struct Counted(Arc<AtomicUsize>);

    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    struct Watched(Arc<Wake>, Arc<AtomicUsize>);

    impl Drop for Watched {
        fn drop(&mut self) {
            self.1.store(1 + usize::from(self.0.is_pending()), Ordering::Relaxed);
        }
    }

    #[test]
    fn a_picture_is_let_go_of_before_the_loop_wakes() {
        let (wake, seen) = (Arc::new(Wake::default()), Arc::default());
        drop(Lease(Some(Box::new(Watched(wake.clone(), Arc::clone(&seen)))), Some(wake.clone())));
        assert_eq!((seen.load(Ordering::Relaxed), wake.is_pending()), (1, true));
    }

    /// Memory of our GPU with these four bytes over and over, in rows for both planes of a picture.
    fn filled(g: &Exporter, device: &gpu::Device, queue: &gpu::Queue, bytes: [u8; 4]) -> Option<Shared> {
        let [b, green, r, a] = bytes.map(|v| f64::from(v) / 255.0);
        let (size, offered) = ((SIZE.0 / 4, SIZE.1 * 3 / 2), [(DRM_FORMAT_ARGB8888, DRM_FORMAT_MOD_LINEAR)]);
        let made = g.picture(size, false, &offered, |texture, hand_over| {
            let view = texture.create_view(&Default::default());
            let mut encoder = device.create_command_encoder(&Default::default());
            let load = gpu::LoadOp::Clear(gpu::Color { r, g: green, b, a });
            encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: gpu::Operations { load, store: gpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            hand_over(&mut encoder);
            queue.submit([encoder.finish()]);
        });
        made.map(|m| m.unwrap().1)
    }

    fn picture(s: &Shared, matrix: YuvMatrix, done: &Arc<AtomicUsize>) -> Dmabuf {
        let plane = |offset| DmabufPlane { file: s.fd.try_clone().unwrap(), offset, stride: s.stride };
        Dmabuf {
            size: SIZE,
            ten_bits: false,
            modifier: s.modifier,
            planes: [plane(s.offset), plane(s.offset + s.stride * SIZE.1)],
            matrix,
            full_range: false,
            hdr: None,
            device: None,
            lease: Box::new(Counted(done.clone())),
        }
    }

    #[test]
    fn a_decoders_pictures_are_drawn_and_given_back() {
        let off = Offscreen::default();
        let (adapter, device, queue) =
            off.with(|p| (p.gpu.adapter.clone(), p.gpu.device.clone(), p.gpu.queue.clone())).unwrap();
        let Some(exporter) = Exporter::new(&adapter, &device) else {
            return eprintln!("this GPU doesn't share its memory");
        };
        if !exporter.for_video(Depth::Eight).contains(&DRM_FORMAT_MOD_LINEAR) {
            return eprintln!("this GPU has no videos in rows: {:x?}", exporter.for_video(Depth::Eight));
        }
        // Brightness takes turns between the two, which are U and V as well.
        let all = [[90, 200], [150, 40]];
        let made = all.map(|[u, v]| filled(&exporter, &device, &queue, [u, v, u, v]));
        let [Some(first), Some(second)] = made else { return eprintln!("this GPU doesn't draw in rows") };

        let whole = Rect::new(0.0, 0.0, f64::from(SIZE.0), f64::from(SIZE.1));
        let source = || TextureSource::External(7);
        let image = Cmd::from(ImageCmd {
            source: source(),
            src: whole,
            dst: whole,
            radii: [0.0; 4],
            sampling: Sampling::default(),
            tint: Color::WHITE,
        });
        // It can't read planes.
        let effect = Cmd::from(EffectCmd::new(source(), whole));
        let draw = |cmd: &Cmd| {
            let list = Rc::new(DisplayList { cmds: vec![cmd.clone()] });
            off.render(&Frame { list, size: Size::new(whole.w, whole.h), clear: Color::BLACK }, 1.0).unwrap().rgba
        };

        let rgb = |y: u8, uv: [u8; 2], [kr, kb]: [f64; 2]| {
            let [u, v] = uv.map(|c| (f64::from(c) - 128.0) / 224.0);
            let y = (f64::from(y) - 16.0) / 219.0;
            let (r, b) = (y + 2.0 * (1.0 - kr) * v, y + 2.0 * (1.0 - kb) * u);
            [r, (y - kr * r - kb * b) / (1.0 - kr - kb), b].map(|c| (c * 255.0).clamp(0.0, 255.0))
        };
        // Two pixels that are side by side.
        let check = |got: &[u8], wide: u32, want: [[f64; 3]; 2], what: &str| {
            for (x, want) in [10, 11].into_iter().zip(want) {
                let got = &got[(wide as usize * 9 + x) * 4..][..3];
                let close = got.iter().zip(want).all(|(got, want)| (f64::from(*got) - want).abs() < 3.0);
                assert!(close, "{what}: {got:?} for {want:?}");
            }
        };

        let (mut pictures, done) = (Pictures::default(), Arc::default());
        let (bt601, bt709) = ((YuvMatrix::Bt601, [0.299, 0.114]), (YuvMatrix::Bt709, [0.2126, 0.0722]));
        for (n, (matrix, [kr, kb])) in [bt601, bt601, bt709, bt709].into_iter().enumerate() {
            let (memory, [even, odd]) = ([&first, &second][n % 2], all[n % 2]);
            let picture = picture(memory, matrix, &done);
            let (textures, colours) = pictures.take(&exporter, (&device, &queue), picture, None).unwrap();
            off.with(|p| p.set_planes(7, textures.each_ref(), colours)).unwrap();
            for (cmd, what) in [(&image, "image"), (&effect, "effect")] {
                check(&draw(cmd), SIZE.0, [even, odd].map(|y| rgb(y, [even, odd], [kr, kb])), &format!("{n}, {what}"));
            }
        }
        // Each memory was imported once.
        assert_eq!(pictures.buffers.len(), 2);

        // In P010, of half the width as each number has two bytes.
        let mut deep = 0;
        if exporter.for_video(Depth::Ten).contains(&DRM_FORMAT_MOD_LINEAR) {
            let memory = filled(&exporter, &device, &queue, [0, 150, 0, 120]).unwrap();
            let (hdr, half) = (Hdr { curve: HdrCurve::Pq, primaries: Primaries::Bt2020, peak: None }, SIZE.0 / 2);
            let part = Rect::new(0.0, 0.0, f64::from(half), whole.h);
            // As in the test of `hdr.wgsl`.
            let bright = [[0.0, 121.1, 255.0], [0.0, 114.9, 255.0]];
            let plain = [150, 120].map(|y| rgb(y, [150, 120], [0.2627, 0.0593]));
            for (hdr, want) in [(None, plain), (Some(hdr), bright)] {
                deep += 1;
                let same = picture(&memory, YuvMatrix::Bt2020, &done);
                let picture = Dmabuf { size: (half, SIZE.1), ten_bits: true, hdr, ..same };
                let (textures, colours) = pictures.take(&exporter, (&device, &queue), picture, None).unwrap();
                off.with(|p| p.set_planes(7, textures.each_ref(), colours)).unwrap();
                let Cmd::Image(image) = image.clone() else { unreachable!() };
                check(&draw(&Cmd::from(ImageCmd { src: part, dst: part, ..*image })), SIZE.0, want, "ten bits");
            }
            assert_eq!(pictures.buffers.len(), 3);
        } else {
            eprintln!("this GPU has no videos of ten bits in rows: {:x?}", exporter.for_video(Depth::Ten));
        }

        // What can't be drawn is let go of as well.
        let odd = Dmabuf { modifier: 77, ..picture(&first, YuvMatrix::Bt709, &done) };
        assert!(pictures.take(&exporter, (&device, &queue), odd, None).is_err());
        let short = Dmabuf { size: (SIZE.0, SIZE.1 * 40), ..picture(&first, YuvMatrix::Bt709, &done) };
        assert!(pictures.take(&exporter, (&device, &queue), short, None).is_err());
        finish(&device, PATIENCE).unwrap();
        assert_eq!(done.load(Ordering::Relaxed), 6 + deep);
    }
}
