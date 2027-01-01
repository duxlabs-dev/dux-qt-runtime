//! Pictures that other processes drew. One is taken when a paint asks for it: of those that come faster only the last
//! costs anything, and none of them while nothing shows it.

use std::collections::HashMap;
use std::sync::Arc;

use rune_gpu as gpu;
use rune_media_surface::{NativeSurface, native_surface::SurfaceImporter};

use super::{Images, Shared, make_texture, write_region};
use crate::gpu::Gpu;

/// More parts than this are uploaded as the box around them.
const PARTS: usize = 16;

pub(crate) enum ClientPicture {
    /// In the GPU's memory, each in a surface of its own.
    Gpu(NativeSurface),
    Pixels(ClientPixels),
    /// The last one again, or other contents in the memory it is in.
    Again {
        changed: bool,
    },
}

pub(crate) struct ClientPixels {
    pub bytes: Arc<dyn AsRef<[u8]> + Send + Sync>,
    pub like: Like,
    /// Left, top, width and height of what changed since the one given before, all within it. `None` for all of it.
    pub damage: Option<Vec<[u32; 4]>>,
}

/// What a picture needs of its texture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Like {
    pub size: (u32, u32),
    pub format: gpu::TextureFormat,
    /// What is in place of its alpha says nothing.
    pub opaque: bool,
}

#[derive(Default)]
struct Client {
    next: Option<(u64, ClientPicture)>,
    /// Of the last one given, if that was pixels.
    given: Option<Like>,
    drawn: Option<u64>,
    refused: Option<String>,
}

#[derive(Default)]
pub(super) struct Clients {
    all: HashMap<u64, Client>,
    /// Something became of a picture.
    news: bool,
}

impl Clients {
    pub fn knows(&self, id: u64) -> bool {
        self.all.contains_key(&id)
    }
}

/// What became of the pictures for a texture: the number of the one that was drawn last, and why one wasn't.
pub(crate) struct ClientNews {
    pub id: u64,
    pub drawn: Option<u64>,
    pub refused: Option<String>,
}

fn around(parts: &[[u32; 4]]) -> [u32; 4] {
    let (left, top) = parts.iter().fold((u32::MAX, u32::MAX), |(x, y), p| (x.min(p[0]), y.min(p[1])));
    let (right, bottom) = parts.iter().fold((0, 0), |(x, y), p| (x.max(p[0] + p[2]), y.max(p[1] + p[3])));
    [left, top, right - left, bottom - top]
}

impl Images {
    /// What a texture draws from the next paint on, with its number. `None` for nothing.
    pub fn set_client(&mut self, g: &Gpu, id: u64, picture: Option<(u64, ClientPicture)>) -> Result<(), String> {
        let Some(picture) = picture else {
            self.clients.all.entry(id).and_modify(|c| (c.next, c.given) = (None, None)).or_default();
            self.forget_client(g, id);
            return Ok(());
        };
        if let (_, ClientPicture::Pixels(p)) = &picture {
            let (w, h, max) = (p.like.size.0, p.like.size.1, g.max_texture());
            if w == 0 || h == 0 || w > max || h > max {
                return Err(format!("no pictures of {w} by {h}"));
            }
            let len = (*p.bytes).as_ref().len();
            if len as u64 != u64::from(w) * u64::from(h) * 4 {
                return Err(format!("a picture of {w} by {h} has {len} bytes"));
            }
        }
        let client = self.clients.all.entry(id).or_default();
        let given = std::mem::take(&mut client.given);
        client.next = Some(match (picture, client.next.take()) {
            ((number, ClientPicture::Again { changed }), before) => {
                client.given = given;
                let waits = before.map(|(_, waits)| match waits {
                    ClientPicture::Again { changed: before } => ClientPicture::Again { changed: changed || before },
                    other => other,
                });
                (number, waits.unwrap_or(ClientPicture::Again { changed }))
            }
            ((number, ClientPicture::Pixels(mut p)), before) => {
                client.given = Some(p.like);
                let skipped = match before {
                    Some((_, ClientPicture::Pixels(skipped))) => skipped.damage,
                    _ => Some(Vec::new()),
                };
                p.damage = p.damage.zip(skipped).filter(|_| given == Some(p.like)).map(|(mut now, skipped)| {
                    now.extend(skipped);
                    now.retain(|p| p[2] > 0 && p[3] > 0);
                    if now.len() > PARTS { vec![around(&now)] } else { now }
                });
                (number, ClientPicture::Pixels(p))
            }
            (next, _) => next,
        });
        Ok(())
    }

    pub fn drop_client(&mut self, g: &Gpu, id: u64) {
        self.clients.all.remove(&id);
        self.forget_client(g, id);
    }

    pub fn client_news(&mut self) -> Vec<ClientNews> {
        if !std::mem::take(&mut self.clients.news) {
            return Vec::new();
        }
        let all = self.clients.all.iter_mut();
        all.map(|(id, c)| ClientNews { id: *id, drawn: c.drawn, refused: c.refused.take() }).collect()
    }

    /// Has the newest picture drawn. One that can't be leaves the last.
    pub(super) fn take_client(&mut self, g: &Gpu, id: u64) {
        let Some((number, picture)) = self.clients.all.get_mut(&id).and_then(|c| c.next.take()) else { return };
        let taken = match picture {
            ClientPicture::Gpu(surface) => self.take_shared(g, id, surface),
            ClientPicture::Pixels(p) => {
                self.take_pixels(g, id, &p);
                Ok(())
            }
            ClientPicture::Again { changed } => {
                if changed && let Some(i) = self.external.get_mut(&id) {
                    i.version += 1;
                }
                Ok(())
            }
        };
        self.clients.news = true;
        if let Some(client) = self.clients.all.get_mut(&id) {
            match taken {
                Ok(()) => client.drawn = Some(number),
                Err(why) => client.refused = Some(why),
            }
        }
    }

    /// Lets go of what the texture draws, and of nothing else: the paint may have begun to draw what others show.
    fn forget_client(&mut self, g: &Gpu, id: u64) {
        if let Some(Shared { surface, .. }) = self.shared.remove(&id) {
            self.whole.remove(&id);
            self.let_go(g, &surface);
        }
        self.external.remove(&id);
    }

    /// Has the importer forget a surface. It would do so by itself only once others were drawn a few times.
    fn let_go(&mut self, g: &Gpu, surface: &NativeSurface) {
        surface.clear();
        if let Some(importer) = &mut self.importer {
            _ = importer.import(&g.queue, surface);
        }
    }

    fn take_shared(&mut self, g: &Gpu, id: u64, surface: NativeSurface) -> Result<(), String> {
        let importer = self.importer.get_or_insert_with(|| SurfaceImporter::new(&g.device));
        importer.import(&g.queue, &surface)?.ok_or("it isn't there")?;
        if let Some(Shared { surface: old, .. }) = self.shared.insert(id, Shared { surface, now: None }) {
            self.let_go(g, &old);
        }
        self.external.remove(&id);
        Ok(())
    }

    fn take_pixels(&mut self, g: &Gpu, id: u64, p: &ClientPixels) {
        let Like { size, format, opaque } = p.like;
        if self.shared.contains_key(&id) {
            self.forget_client(g, id);
        }
        let fits = self.external.get(&id).is_some_and(|i| i.size == size && i.texture.format() == format);
        if !fits {
            let image = self.image(make_texture(g, size, 1, format, false), size, 1);
            self.external.insert(id, image);
        }
        let Some(image) = self.external.get_mut(&id) else { return };
        let whole = [[0, 0, size.0, size.1]];
        let parts = p.damage.as_deref().filter(|_| fits).unwrap_or(&whole);
        let (bytes, wide) = ((*p.bytes).as_ref(), size.0 as usize * 4);
        for &[x, y, w, h] in parts {
            let rows = bytes.chunks_exact(wide).skip(y as usize).take(h as usize);
            let mut part = Vec::with_capacity(w as usize * h as usize * 4);
            for row in rows {
                part.extend_from_slice(row.get(x as usize * 4..(x + w) as usize * 4).unwrap_or_default());
            }
            if opaque {
                part.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
            }
            if part.len() == w as usize * h as usize * 4 {
                write_region(g, &image.texture, 0, (x, y), (w, h), 4, &part);
                image.version += 1;
            }
        }
    }
}
