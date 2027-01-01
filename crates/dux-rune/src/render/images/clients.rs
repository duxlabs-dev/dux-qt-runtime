//! Pictures that other processes drew. One is taken when a paint asks for it: of those that come faster only the last
//! costs anything, and none of them while nothing shows it.

use std::collections::HashMap;
use std::sync::Arc;

use rune_gpu as gpu;
use rune_media_surface::{NativeSurface, native_surface::SurfaceImporter};

use super::{Images, Shared, make_texture, write_region, write_rows};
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
    /// Opaque if they are like that.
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
    /// It has no alpha, but what would be it is 255.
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

    /// Whether the next paint is to take one from the GPU's memory.
    pub fn next_is_shared(&self, id: u64) -> bool {
        self.all.get(&id).is_some_and(|c| matches!(c.next, Some((_, ClientPicture::Gpu(_)))))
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

/// The same parts with none over another: those that overlap become the box around them.
fn apart(parts: &[[u32; 4]]) -> Vec<[u32; 4]> {
    let overlap = |a: &[u32; 4], b: &[u32; 4]| (0..2).all(|i| a[i] < b[i] + b[i + 2] && b[i] < a[i] + a[i + 2]);
    let mut all = Vec::with_capacity(parts.len());
    for &part in parts {
        let mut part = part;
        while let Some(i) = all.iter().position(|other| overlap(other, &part)) {
            part = around(&[part, all.swap_remove(i)]);
        }
        all.push(part);
    }
    all
}

impl Images {
    /// What a texture draws from the next paint on, with its number. `None` for nothing.
    pub fn set_client(&mut self, g: &Gpu, id: u64, picture: Option<(u64, ClientPicture)>) -> Result<(), String> {
        let Some(picture) = picture else {
            self.clients.all.entry(id).and_modify(|c| (c.next, c.given) = (None, None)).or_default();
            self.forget_external(g, id);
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

    /// Lets go of each picture in the GPU's memory that is out of sight while another waits in its place: its owner has
    /// few to draw into. If what waits turns out to be one that can't be drawn, there is nothing.
    pub fn forget_unseen(&mut self, g: &Gpu, seen: impl Fn(u64) -> bool) {
        let waits = |c: &Client| matches!(c.next, Some((_, ClientPicture::Gpu(_) | ClientPicture::Pixels(_))));
        let all = self.clients.all.iter().filter(|(id, c)| waits(c) && self.shared.contains_key(id) && !seen(**id));
        let all: Vec<_> = all.map(|(id, _)| *id).collect();
        all.into_iter().for_each(|id| self.forget_external(g, id));
    }

    /// Whether there are others than those of clients, which are given again to the next GPU.
    pub fn has_pictures_to_lose(&self) -> bool {
        self.external.keys().chain(self.shared.keys()).any(|id| !self.clients.knows(*id))
    }

    pub fn drop_client(&mut self, g: &Gpu, id: u64) {
        self.clients.all.remove(&id);
        self.forget_external(g, id);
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

    fn take_shared(&mut self, g: &Gpu, id: u64, surface: NativeSurface) -> Result<(), String> {
        let importer = self.importer.get_or_insert_with(|| SurfaceImporter::new(&g.device));
        importer.import(&g.queue, &surface)?.ok_or("it isn't there")?;
        if let Some(Shared { surface: old, .. }) = self.shared.insert(id, Shared { surface, now: None }) {
            self.evict(g, &old);
        }
        self.external.remove(&id);
        Ok(())
    }

    fn take_pixels(&mut self, g: &Gpu, id: u64, p: &ClientPixels) {
        let Like { size, format, .. } = p.like;
        if self.shared.contains_key(&id) {
            self.forget_external(g, id);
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
        for [x, y, w, h] in apart(parts) {
            let [left, top, width, height] = [x, y, w, h].map(|v| v as usize);
            let end = (top + height - 1) * wide + (left + width) * 4;
            let Some(rows) = bytes.get(top * wide + left * 4..end) else { continue };
            if width * 8 < wide {
                // Rune copies what is between the rows too.
                let part: Vec<_> = rows.chunks(wide).flat_map(|row| &row[..width * 4]).copied().collect();
                write_region(g, &image.texture, 0, (x, y), (w, h), 4, &part);
            } else {
                write_rows(g, &image.texture, 0, (x, y), (w, h), wide as u32, rows);
            }
            image.version += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use super::*;

    /// A bar would stand still for as long otherwise.
    #[test]
    fn only_the_end_of_the_process_waits_for_the_gpu() {
        struct Slow(Receiver<()>, Arc<AtomicBool>);
        impl Drop for Slow {
            fn drop(&mut self) {
                _ = self.0.recv();
                std::thread::sleep(Duration::from_millis(50));
                self.1.store(true, Ordering::Relaxed);
            }
        }
        let (go, slow) = channel();
        let gone = Arc::new(AtomicBool::new(false));
        let off = crate::Offscreen::default();
        off.with(|p| {
            crate::gpu::drop_when_done(&p.gpu.device, Slow(slow, gone.clone()));
            p.parts.images.importer = Some(SurfaceImporter::new(&p.gpu.device));
            p.parts.images.retire_importer(&p.gpu);
            p.parts.images.importer = Some(SurfaceImporter::new(&p.gpu.device));
        })
        .unwrap();
        off.lose_gpu();
        let since = Instant::now();
        off.with(|_| ()).unwrap();
        assert!(since.elapsed() < Duration::from_secs(2));
        assert!(!gone.load(Ordering::Relaxed));
        drop(go);
        drop(off);
        assert!(gone.load(Ordering::Relaxed));
    }

    #[test]
    fn parts_that_overlap_are_read_once() {
        let (a, b, c) = ([0, 0, 10, 10], [5, 5, 10, 10], [40, 0, 10, 10]);
        assert_eq!(apart(&[a, c, b]), [c, [0, 0, 15, 15]]);
        // What is around two can meet a third.
        assert_eq!(apart(&[[0, 0, 2, 20], [10, 15, 2, 20], [0, 18, 20, 2]]), [[0, 0, 20, 35]]);
        assert_eq!(apart(&[a, [10, 0, 10, 10]]).len(), 2);
    }
}
