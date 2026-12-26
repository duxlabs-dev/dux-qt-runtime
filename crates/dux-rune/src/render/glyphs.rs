//! The textures of glyphs: the pages of Rune's atlas, and one for those that `text` rasterizes itself.

use rune_gpu as gpu;

use super::sheet::Sheet;
use crate::gpu::Gpu;
use crate::text::Fringes;

pub(crate) struct Glyphs {
    pub sheet: Sheet,
    pages: Vec<(gpu::Texture, gpu::BindGroup)>,
}

impl Glyphs {
    pub fn new(g: &Gpu) -> Self {
        Self { sheet: Sheet::new(g, gpu::TextureFormat::Rgba8Unorm), pages: Vec::new() }
    }

    /// Takes over the pages as they are now. They are other textures once they grow.
    pub fn see<'a>(
        &mut self,
        pages: impl Iterator<Item = &'a gpu::Texture>,
        bind: impl Fn(&gpu::TextureView) -> gpu::BindGroup,
    ) {
        let mut n = 0;
        for page in pages {
            if self.pages.get(n).is_none_or(|(p, _)| p != page) {
                self.pages.truncate(n);
                self.pages.push((page.clone(), bind(&page.create_view(&Default::default()))));
            }
            n += 1;
        }
        self.pages.truncate(n);
    }

    pub fn page(&self, n: u8) -> Option<&gpu::BindGroup> {
        self.pages.get(usize::from(n)).map(|p| &p.1)
    }

    /// Has the pages freed that Rune replaces.
    pub fn forget_pages(&mut self) {
        self.pages.clear();
    }

    pub fn upload(&mut self, g: &Gpu, from: &mut Fringes) {
        if from.uploads().is_empty() {
            return;
        }
        self.sheet.fit(g, from.size());
        for u in from.uploads().drain(..) {
            self.sheet.write(g, u.at, u.size, &u.rgba);
        }
    }
}
