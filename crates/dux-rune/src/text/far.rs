//! The paragraphs of a long text. Shaped letters take eight times the room of the text, so only those of paragraphs in
//! use stay. Of the others there are the lines, and the rest is made again when somebody asks.

use std::any::Any;
use std::ops::{Deref, Range};
use std::rc::Rc;

use dux_scene::{Affinity, Point, Rect, Size, TextLayout, TextLine, TextRequest};
use smallvec::SmallVec;

use super::Maker;
use super::layout::Layout;

/// Bytes of the layouts in use that are kept, in each of a cache's two generations: more than a screen shows.
pub const NEAR_BYTES: usize = 512 << 10;
/// The longest text for which it is worth it. The cache doesn't take what is much larger.
pub const LONGEST: usize = 8 << 10;

pub struct Far {
    maker: Rc<Maker>,
    /// Its name in the cache.
    id: u64,
    text: Rc<str>,
    how: Rc<TextRequest>,
    size: Size,
    natural: f64,
    truncated: bool,
    lines: SmallVec<[TextLine; 1]>,
}

impl std::fmt::Debug for Far {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Far").field("text", &self.text).field("lines", &self.lines).finish_non_exhaustive()
    }
}

impl Far {
    pub fn new(maker: &Rc<Maker>, text: Rc<str>, how: &Rc<TextRequest>) -> Self {
        let id = maker.names.get();
        maker.names.set(id + 1);
        let l = maker.lay_out_near(id, &text, how);
        let (size, natural, truncated) = (l.size, l.natural, l.truncated);
        Self { maker: maker.clone(), id, text, how: how.clone(), size, natural, truncated, lines: l.lines.clone() }
    }

    pub fn is_of(&self, text: &str, how: &Rc<TextRequest>) -> bool {
        Rc::ptr_eq(&self.how, how) && *self.text == *text
    }

    pub fn layout(&self) -> Rc<Layout> {
        let known = self.maker.near.borrow_mut().get(self.id, |_| true);
        known.unwrap_or_else(|| self.maker.lay_out_near(self.id, &self.text, &self.how))
    }
}

/// A layout, or that of a paragraph for as long as it is looked at.
pub enum Of<'a> {
    Own(&'a Layout),
    Near(Rc<Layout>),
}

impl<'a> Of<'a> {
    pub fn layout(layout: &'a Rc<dyn TextLayout>) -> Self {
        let any = layout.as_any();
        match any.downcast_ref::<Far>() {
            Some(f) => Self::Near(f.layout()),
            None => Self::Own(any.downcast_ref().expect("a layout made by this engine")),
        }
    }
}

impl Deref for Of<'_> {
    type Target = Layout;

    fn deref(&self) -> &Layout {
        match self {
            Self::Own(l) => l,
            Self::Near(l) => l,
        }
    }
}

impl TextLayout for Far {
    fn size(&self) -> Size {
        self.size
    }

    fn natural_width(&self) -> f64 {
        self.natural
    }

    fn lines(&self) -> &[TextLine] {
        &self.lines
    }

    fn truncated(&self) -> bool {
        self.truncated
    }

    fn kept(&self) -> Option<usize> {
        self.layout().kept()
    }

    fn caret(&self, pos: usize, affinity: Affinity) -> Rect {
        self.layout().caret(pos, affinity)
    }

    fn hit(&self, p: Point) -> (usize, Affinity) {
        self.layout().hit(p)
    }

    fn range_rects(&self, range: Range<usize>) -> Vec<Rect> {
        self.layout().range_rects(range)
    }

    fn link_at(&self, _: Point) -> Option<Rc<str>> {
        // Links are of spans.
        None
    }

    fn objects(&self) -> Vec<(usize, Rect)> {
        Vec::new()
    }

    fn ink(&self) -> Rect {
        self.layout().ink()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
