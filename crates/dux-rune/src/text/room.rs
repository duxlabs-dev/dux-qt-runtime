//! What is kept of glyphs drawn before.
//!
//! Rune's atlas only lets go of whole pages, once they are full, and shrinks its tables when it is told to. A page has
//! room for some ten thousand glyphs, most of which were for a size or a text that is long gone. So it starts over
//! now and then, and what still shows comes back with the next paint.

use super::emit::Painter;

/// Masks, pages of them, and bytes on the CPU: with one more it starts over.
const MASKS: usize = 4096;
const PAGES: usize = 2;
const BYTES: u64 = 6 << 20;
/// Filled again within this many paints, it was too small for what shows.
const SOON: u32 = 600;
/// Paints between two times that the tables are shrunk to what is in them.
const TRIM: u32 = 256;

/// How much of the above there may be.
pub(super) struct Room {
    times: usize,
    since: u32,
}

impl Default for Room {
    fn default() -> Self {
        Self { times: 1, since: 0 }
    }
}

impl Room {
    fn outgrown(&mut self, now: u32, masks: usize, pages: usize, bytes: u64) -> bool {
        let n = self.times;
        if masks <= MASKS * n && pages <= PAGES * n && bytes <= BYTES * n as u64 {
            return false;
        }
        self.times = if now.wrapping_sub(self.since) < SOON { n * 2 } else { 1 };
        self.since = now;
        true
    }
}

impl Painter {
    /// To call between paints. Whether all masks in Rune's atlas are gone, and with them the places of those in earlier instances.
    pub fn clear_out(&mut self) -> bool {
        if self.paint.is_multiple_of(TRIM) {
            self.atlas.trim_unused();
        }
        let a = &self.atlas;
        let bytes = a.cpu_residency().allocated_bytes;
        let outgrown = self.room.outgrown(self.paint, a.glyph_entries(), a.page_count(), bytes);
        // Those are told apart by their generation.
        if self.fringe_room.outgrown(self.paint, self.fringes.masks(), 1, 0) {
            self.fringes.make_room(u32::MAX, 0);
        }
        if outgrown {
            self.atlas.release_masks_keeping_backing();
        }
        outgrown
    }
}

#[test]
fn it_starts_over_when_full_and_grows_when_that_is_too_often() {
    let mut r = Room::default();
    assert!(!r.outgrown(1000, MASKS, PAGES, BYTES));
    assert!(r.outgrown(1000, MASKS + 1, 1, 0) && r.times == 1);
    assert!(r.outgrown(1010, MASKS + 1, 1, 0) && r.times == 2);
    assert!(!r.outgrown(1020, MASKS * 2, PAGES * 2, BYTES * 2));
    assert!(r.outgrown(1010 + SOON, 1, PAGES * 2 + 1, 0) && r.times == 1);
}
