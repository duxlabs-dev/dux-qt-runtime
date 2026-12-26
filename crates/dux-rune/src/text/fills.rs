//! Fills the masks a frame's glyphs asked for, on several threads when they are many: a window's first frame has
//! hundreds.

use rune_text_raster::atlas::Atlas;
use rune_text_raster::atlas::fill::QueuedFill;
use rune_text_raster::outline::{F8, RowGroupsScratch, Support, fill_shared_arena, share_rows_into};

use crate::share::share;

/// Texels worth a thread of their own, which takes as long to start as a thousand of them to fill.
const SHARE: usize = 4000;

/// From here on, glyphs only take their place in the atlas, until [`fill`]. To call for each frame: the renderer sets
/// what it supports itself.
pub(super) fn put_off(atlas: &mut Atlas) {
    atlas.outlines.set_support(Support::MasksOnly);
}

/// Which page is at each place, and how often it changed.
pub(crate) type Pages = [(u64, u64); 4];

/// `None` while something waits to be uploaded, and for more pages than are worth it.
pub(super) fn pages(atlas: &Atlas) -> Option<Pages> {
    let mut all = Pages::default();
    let n = atlas.page_count();
    let waits = |p| atlas.page_needs_upload(p) || atlas.page_has_pending_fills(p) || atlas.page_needs_full_resend(p);
    if n > all.len() || (0..n).any(waits) {
        return None;
    }
    all.iter_mut().zip(0..n).for_each(|(at, p)| *at = (atlas.page_epoch(p), atlas.page_content_rev(p)));
    Some(all)
}

pub(super) fn fill(atlas: &mut Atlas) {
    let pages = atlas.take_cpu_fills();
    if pages.is_empty() {
        return;
    }
    let (pages, fills): (Vec<usize>, Vec<QueuedFill>) =
        pages.into_iter().flat_map(|(page, fills)| fills.into_iter().map(move |f| (page, f))).unzip();
    // Those of a glyph at several fractions of a pixel are cheaper together.
    let mut groups = RowGroupsScratch::default();
    share_rows_into(&fills, &mut groups);
    let texels: usize = fills.iter().map(|f| (f.rect[2] * f.rect[3]) as usize).sum();
    let outlines = &atlas.outlines;
    let parts = share(groups.len(), texels / SHARE, |all| {
        let (mut bytes, mut done, mut ends) = (Vec::new(), Vec::new(), Vec::new());
        for group in all.filter_map(|n| groups.get(n)) {
            fill_shared_arena::<F8>(outlines, &fills, group, &mut bytes, &mut ends, None);
            done.extend(group.iter().zip(ends.windows(2)).map(|(&i, e)| (i as usize, e[0]..e[1])));
        }
        (bytes, done)
    });
    for (bytes, done) in parts {
        for (i, at) in done {
            atlas.write_cpu_fill(pages[i], fills[i].rect, &bytes[at]);
        }
    }
}
