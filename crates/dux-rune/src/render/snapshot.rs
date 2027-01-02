use std::any::Any;
use std::sync::{Arc, Mutex};

use dux_scene::{Buffer, Frame, Lines, Pixels, Sampling, Snapshot};
use rune_gpu as gpu;
use rune_staging::Readback;

use super::Painter;
use crate::gpu::{FORMAT, Gpu, PATIENCE, finish};

pub(super) struct Grab {
    device: gpu::Device,
    texture: gpu::Texture,
    backup: Mutex<Backup>,
}

enum Backup {
    Staged(Readback),
    Read(Arc<Pixels>),
}

impl Snapshot for Grab {
    fn size(&self) -> (u32, u32) {
        (self.texture.width(), self.texture.height())
    }

    fn bytes(&self) -> usize {
        let (width, height) = self.size();
        let backup = match &*self.backup.lock().unwrap() {
            Backup::Staged(s) => s.buffer().size() as usize,
            Backup::Read(p) => p.rgba.len(),
        };
        width as usize * height as usize * 4 + backup
    }

    fn pixels(self: Arc<Self>) -> Option<Arc<Pixels>> {
        let mut backup = self.backup.lock().unwrap();
        let staged = match &*backup {
            Backup::Read(p) => return Some(p.clone()),
            Backup::Staged(s) => s,
        };
        let (width, height) = self.size();
        let row = width as usize * 4;
        let mut rgba = Buffer::zeroed(row * height as usize);
        self.read(staged, |lines| {
            for (to, from) in rgba.chunks_exact_mut(row).zip(lines.bytes.chunks(lines.stride)) {
                for (to, [b, g, r, a]) in to.as_chunks_mut().0.iter_mut().zip(from.as_chunks().0) {
                    *to = [*r, *g, *b, *a];
                }
            }
        })?;
        let pixels = Arc::new(Pixels { width, height, rgba });
        *backup = Backup::Read(pixels.clone());
        Some(pixels)
    }

    fn look(&self, read: &mut dyn FnMut(Lines<'_>)) -> bool {
        match &*self.backup.lock().unwrap() {
            Backup::Read(p) => read(Lines { bytes: &p.rgba, stride: p.width as usize * 4, is_bgra: false }),
            Backup::Staged(s) => return self.read(s, read).is_some(),
        }
        true
    }
}

impl Grab {
    fn read(&self, staged: &Readback, read: impl FnOnce(Lines<'_>)) -> Option<()> {
        let mapped = || staged.buffer().slice(..).get_mapped_range().ok();
        let bytes = mapped().or_else(|| {
            finish(&self.device, PATIENCE).ok()?;
            mapped()
        })?;
        read(Lines { bytes: &bytes, stride: staged.padded_row() as usize, is_bgra: true });
        Some(())
    }
}

pub(super) fn texture(s: &dyn Snapshot, g: &Gpu, sampling: Sampling) -> Option<gpu::Texture> {
    let grab = (s as &dyn Any).downcast_ref::<Grab>()?;
    (grab.device == g.device && !sampling.mipmap).then(|| grab.texture.clone())
}

impl Painter {
    pub fn drop_grabs(&mut self) {
        self.grabs.clear();
    }

    fn reuse_grab(&mut self, size: (u32, u32)) -> Option<(gpu::Texture, Readback)> {
        loop {
            let i = self.grabs.iter().position(|g| g.size() == size && Arc::strong_count(g) == 1)?;
            let grab = Arc::try_unwrap(self.grabs.swap_remove(i)).ok()?;
            let Backup::Staged(staged) = grab.backup.into_inner().unwrap() else { continue };
            staged.buffer().unmap();
            return Some((grab.texture, staged));
        }
    }

    fn new_grab(&self, (width, height): (u32, u32)) -> (gpu::Texture, Readback) {
        let device = self.gpu.device.clone();
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("item grab"),
            size: gpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: FORMAT,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT
                | gpu::TextureUsages::COPY_SRC
                | gpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        // A later device cannot read this texture after a reset.
        let staged = Readback::new(&device, "item grab backup", width, height, 4);
        (texture, staged)
    }

    pub(crate) fn snapshot(&mut self, frame: &Frame, scale: f64) -> Result<Arc<dyn Snapshot>, String> {
        let size = self.picture_size(frame, scale)?;
        let (texture, staged) = self.reuse_grab(size).unwrap_or_else(|| self.new_grab(size));
        let view = texture.create_view(&Default::default());
        self.draw_picture(frame, scale, true, &view, size, |e| staged.copy_from(e, &texture))?;
        staged.buffer().slice(..).map_async(gpu::MapMode::Read, |_| {});
        let grab =
            Arc::new(Grab { device: self.gpu.device.clone(), texture, backup: Mutex::new(Backup::Staged(staged)) });
        if grab.bytes() <= 32 << 20 {
            if self.grabs.len() == 2 {
                self.grabs.remove(0);
            }
            self.grabs.push(grab.clone());
        }
        Ok(grab)
    }
}

#[test]
#[cfg(not(feature = "null-gpu"))]
fn a_new_grab_can_only_reuse_a_discarded_picture() {
    use dux_scene::{Color, Size};

    fn storage(s: &dyn Snapshot) -> (gpu::Texture, gpu::Buffer) {
        let g = (s as &dyn Any).downcast_ref::<Grab>().unwrap();
        let held = g.backup.lock().unwrap();
        let Backup::Staged(staged) = &*held else { panic!("already read") };
        (g.texture.clone(), staged.buffer().clone())
    }

    let off = crate::Offscreen::default();
    let mut scene = Frame { list: Default::default(), size: Size::new(73., 3.), clear: Color::WHITE };
    let first = off.snapshot(&scene, 1.).unwrap();
    let initial = storage(&*first);
    scene.clear = Color::BLACK;
    let second = off.snapshot(&scene, 1.).unwrap();
    let spare = storage(&*second);
    assert!(initial.0 != spare.0 && initial.1 != spare.1);
    drop(second);
    scene.clear = Color::from_u8(14, 33, 75, 255);
    let next = off.snapshot(&scene, 1.).unwrap();
    assert!(storage(&*next) == spare);
    assert_eq!(&first.pixels().unwrap().rgba[..4], &[255; 4]);
    assert_eq!(&next.pixels().unwrap().rgba[..4], &[14, 33, 75, 255]);
    let discarded = storage(&*off.snapshot(&scene, 1.).unwrap());
    #[cfg(target_os = "linux")]
    {
        off.rest_ready_to_grab();
        assert!(storage(&*off.snapshot(&scene, 1.).unwrap()) == discarded);
    }
    off.rest();
    let last = storage(&*off.snapshot(&scene, 1.).unwrap());
    assert!(last.0 != discarded.0 && last.1 != discarded.1);
}
