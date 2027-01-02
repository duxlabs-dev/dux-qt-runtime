//! A texture that many small pictures share and that grows with them.

use rune_gpu as gpu;

use super::images::write_region;
use crate::gpu::Gpu;

pub(crate) struct Sheet {
    texture: gpu::Texture,
    pub view: gpu::TextureView,
    size: (u32, u32),
    format: gpu::TextureFormat,
    fresh: bool,
}

/// One texel until something shows up.
const EMPTY: (u32, u32) = (1, 1);

impl Sheet {
    pub fn new(g: &Gpu, format: gpu::TextureFormat) -> Self {
        let (texture, view) = make(g, EMPTY, format);
        Self { texture, view, size: EMPTY, format, fresh: true }
    }

    /// Whether the view is a new one since this was last asked.
    pub fn take_fresh(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }

    /// Gives it another size. What it has stays.
    pub fn fit(&mut self, g: &Gpu, size: (u32, u32)) {
        if size == self.size {
            return;
        }
        let (texture, view) = make(g, size, self.format);
        if self.size != EMPTY {
            let mut encoder = g.device.create_command_encoder(&Default::default());
            let kept = (size.0.min(self.size.0), size.1.min(self.size.1));
            encoder.copy_texture_to_texture(
                self.texture.as_image_copy(),
                texture.as_image_copy(),
                gpu::Extent3d { width: kept.0, height: kept.1, depth_or_array_layers: 1 },
            );
            g.queue.submit([encoder.finish()]);
        }
        (self.texture, self.view, self.size, self.fresh) = (texture, view, size, true);
    }

    pub fn write(&self, g: &Gpu, at: (u32, u32), size: (u32, u32), data: &[u8]) {
        // The place may have been another's that a held frame draws.
        g.send();
        let texel = self.format.block_copy_size(None).expect("a colour format");
        write_region(g, &self.texture, 0, at, size, texel, data);
    }
}

fn make(g: &Gpu, (width, height): (u32, u32), format: gpu::TextureFormat) -> (gpu::Texture, gpu::TextureView) {
    let texture = g.device.create_texture(&gpu::TextureDescriptor {
        label: Some("dux sheet"),
        size: gpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format,
        usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST | gpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    (texture, view)
}
