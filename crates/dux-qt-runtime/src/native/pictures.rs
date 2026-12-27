use std::collections::HashMap;

use dux_quick::image;
use dux_scene::Size;
use rune::Pixels;

use super::*;

const KEPT: usize = 256;

type Key = (String, [u64; 2]);

#[derive(Clone)]
struct Kept {
    /// Of the window when it was asked for. Until that one comes, the picture is what was there before.
    scale: f64,
    picture: Option<Pixels>,
}

#[derive(Default)]
struct Loaded {
    recent: HashMap<Key, Kept>,
    before: HashMap<Key, Kept>,
}

/// Pictures as QML's `Image` loads them: theme icons and other `image://` sources, files, `qrc:` and the network.
/// Decoding runs on the workers of Quick. A `#[qml(pictures)]` field of a view holds them.
#[derive(Clone)]
pub struct Pictures {
    owner: WeakObj,
    redraw: fn(&Obj),
    loaded: Rc<RefCell<Loaded>>,
}

impl Pictures {
    pub fn new<S: View>(o: &Obj) -> Self {
        Self { owner: o.downgrade(), redraw: Mount::<S>::redraw, loaded: Rc::default() }
    }

    /// The picture for a logical size, or `None` until it is there. The view draws again when it arrives.
    pub fn get(&self, source: &str, size: Size) -> Option<Pixels> {
        if source.is_empty() {
            return None;
        }
        let o = self.owner.upgrade()?;
        let scale = image::scale(&o);
        let key = (source.to_owned(), [size.w.to_bits(), size.h.to_bits()]);
        let known = self.loaded.borrow_mut().find(&key);
        if known.as_ref().is_some_and(|known| known.scale == scale) {
            return known?.picture;
        }
        self.ask(&o, key, size, Kept { scale, picture: known.and_then(|known| known.picture) })
    }

    #[cold]
    fn ask(&self, o: &Obj, key: Key, size: Size, until: Kept) -> Option<Pixels> {
        let scale = until.scale;
        self.loaded.borrow_mut().keep(key.clone(), until);
        let loaded = Rc::downgrade(&self.loaded);
        let is_late = Rc::new(Cell::new(false));
        let (redraw, at, late) = (self.redraw, key.clone(), is_late.clone());
        image::picture(o, &key.0, size, move |o, result| {
            let Some(loaded) = loaded.upgrade() else { return };
            if loaded.borrow_mut().find(&at).is_some_and(|known| known.scale != scale) {
                return;
            }
            match result {
                Ok(picture) => loaded.borrow_mut().keep(at, Kept { scale, picture: Some(straight(&picture)) }),
                Err(why) => return o.warn(&why),
            }
            if late.get() {
                redraw(o);
            }
        });
        is_late.set(true);
        self.loaded.borrow_mut().find(&key)?.picture
    }
}

impl Loaded {
    fn find(&mut self, key: &Key) -> Option<Kept> {
        if let Some(known) = self.recent.get(key) {
            return Some(known.clone());
        }
        let (key, known) = self.before.remove_entry(key)?;
        self.keep(key, known.clone());
        Some(known)
    }

    fn keep(&mut self, key: Key, kept: Kept) {
        if self.recent.len() >= KEPT {
            self.before = std::mem::take(&mut self.recent);
        }
        self.recent.insert(key, kept);
    }
}

fn straight(picture: &dux_scene::Pixels) -> Pixels {
    let mut rgba = picture.rgba.to_vec();
    for texel in rgba.as_chunks_mut::<4>().0.iter_mut().filter(|t| !matches!(t[3], 0 | 255)) {
        let alpha = u32::from(texel[3]);
        for c in &mut texel[..3] {
            *c = ((u32::from(*c) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
    Pixels::from_rgba(picture.width, picture.height, rgba)
}
