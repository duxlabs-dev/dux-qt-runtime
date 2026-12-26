//! Places boxes in a texture, in rows of about their height.

/// Any GPU takes this width.
const WIDTH: u32 = 2048;
/// As much height as is taken for more room before what is old is thrown away.
const ENOUGH: u32 = 1024;
/// The largest height that is taken without asking what the GPU can do.
const LARGE: u32 = 4096;
/// A height that is worth keeping at rest whatever is in it.
const SMALL: u32 = 256;

#[derive(Debug, Default)]
pub(crate) struct Shelves {
    size: (u32, u32),
    /// Top, height, used width.
    rows: Vec<(u32, u32, u32)>,
    /// Paints that have yet to begin, of the two after it started over at rest.
    fresh: u8,
    /// The height that the first of them took.
    needed: u32,
    /// Texels taken since the paint began.
    taken: u32,
}

impl Shelves {
    /// The texture's size: none before the first box, and more as they come.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn alloc(&mut self, (w, h): (u32, u32)) -> Option<(u32, u32)> {
        self.size = (self.size.0.max(WIDTH), self.size.1.max(64));
        if w > self.size.0 {
            return None;
        }
        let tight = |row: u32| row >= h && row <= h + h / 4 + 2;
        if let Some(s) = self.rows.iter_mut().find(|s| tight(s.1) && s.2 + w <= self.size.0) {
            s.2 += w;
            self.taken += w * h;
            return Some((s.2 - w, s.0));
        }
        let top = self.rows.last().map_or(0, |s| s.0 + s.1);
        while top + h > self.size.1 {
            // Emptying it would only have this paint draw again what it has just drawn.
            let is_new = self.size.1 < LARGE && self.taken >= self.size.0 * self.size.1 / 4;
            if self.size.1 >= ENOUGH && !is_new {
                return None;
            }
            self.size.1 *= 2;
        }
        self.rows.push((top, h, w));
        self.taken += w * h;
        Some((0, top))
    }

    /// Empties it for a small texture when it has a large one. Then what shows is drawn again, so if that turns out to
    /// need the large one it stays.
    pub fn rest(&mut self) -> bool {
        if self.size.1 <= SMALL.max(self.needed) {
            return false;
        }
        *self = Self { fresh: 2, ..Self::default() };
        true
    }

    /// Once a paint, ahead of its boxes.
    pub fn tick(&mut self) {
        if self.fresh == 1 {
            self.needed = self.size.1;
        }
        self.fresh = self.fresh.saturating_sub(1);
        self.taken = 0;
    }

    /// Empties it, and on repeated trouble within one frame doubles it. False at `max`, the GPU's limit.
    pub fn make_room(&mut self, max: u32, attempt: u32) -> bool {
        self.rows.clear();
        self.taken = 0;
        let (w, h) = (self.size.0.max(WIDTH), self.size.1.max(ENOUGH));
        self.size = if attempt == 0 {
            (w, h)
        } else if (w, h) == (max, max) {
            return false;
        } else if w > h {
            (w, (h * 2).min(max))
        } else {
            ((w * 2).min(max), h)
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Shelves;

    #[test]
    fn grows_before_it_is_full() {
        let mut s = Shelves::default();
        assert_eq!(s.size(), (0, 0));
        assert_eq!(s.alloc((1000, 40)), Some((0, 0)));
        assert_eq!(s.size(), (2048, 64));
        assert_eq!((s.alloc((1000, 38)), s.alloc((1000, 40))), (Some((1000, 0)), Some((0, 40))));
        assert_eq!(s.size(), (2048, 128));
        assert_eq!((s.alloc((10, 900)), s.size()), (Some((0, 80)), (2048, 1024)));
        assert_eq!((s.alloc((10, 60)), s.size()), (None, (2048, 1024)));
        assert!(s.make_room(4096, 0));
        assert_eq!((s.alloc((10, 60)), s.size()), (Some((0, 0)), (2048, 1024)));
        assert_eq!(s.alloc((3000, 10)), None);
        assert!(s.make_room(4096, 1) && s.make_room(4096, 2));
        assert_eq!(s.size(), (4096, 2048));
        assert!(s.make_room(4096, 3) && !s.make_room(4096, 4));
    }

    #[test]
    fn grows_for_what_one_paint_draws() {
        let mut s = Shelves::default();
        for n in 0..8 {
            assert_eq!(s.alloc((2000, 300)), Some((0, n * 300)));
        }
        assert_eq!(s.size(), (2048, 4096));
        // Most of it is older then.
        s.tick();
        assert!((0..20).any(|_| s.alloc((2000, 300)).is_none()) && s.size() == (2048, 4096));
    }

    #[test]
    fn starts_over_at_rest_unless_all_of_it_shows() {
        let mut s = Shelves::default();
        let paint = |s: &mut Shelves, rows: u32| {
            s.tick();
            s.alloc((2000, rows)).unwrap();
        };
        paint(&mut s, 200);
        assert!(!s.rest() && s.size().1 == 256);
        paint(&mut s, 300);
        assert!(s.rest() && s.size() == (0, 0));
        paint(&mut s, 400);
        paint(&mut s, 60);
        assert!(!s.rest() && s.size().1 == 512);
        paint(&mut s, 300);
        assert!(s.rest());
    }
}
