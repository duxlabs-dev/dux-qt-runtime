//! The paragraphs of a long text. Shaped letters take eight times the room of the text, so only those of paragraphs in
//! use stay. Of the others there are the lines, and the rest is made again when somebody asks.

use std::any::Any;
use std::ops::{Deref, Range};
use std::rc::Rc;

use dux_scene::{Affinity, MakeRequest, Point, Rect, Size, TextLayout, TextLine, TextRequest};
use smallvec::SmallVec;

use super::Maker;
use super::layout::Layout;

/// Bytes of the layouts in use that are kept, in each of a cache's two generations: more than a screen shows.
pub const NEAR_BYTES: usize = 512 << 10;
/// The longest text for which it is worth it. The cache doesn't take what is much larger.
pub const LONGEST: usize = 8 << 10;

/// What a paragraph is laid out from.
pub enum Paragraph {
    Plain(Rc<str>, Rc<TextRequest>),
    Formatted(Rc<MakeRequest>),
}

impl Paragraph {
    fn lay_out(&self, maker: &Maker) -> Layout {
        match self {
            Self::Plain(text, how) => maker.lay_out_once(text, how),
            Self::Formatted(make) => {
                let how = make(&|font| maker.font(font).metrics);
                maker.lay_out_once(&how.text, &how)
            }
        }
    }
}

pub struct Far {
    maker: Rc<Maker>,
    /// Its name in the cache.
    id: u64,
    of: Paragraph,
    size: Size,
    natural: f64,
    truncated: bool,
    lines: SmallVec<[TextLine; 1]>,
}

impl std::fmt::Debug for Far {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Far").field("lines", &self.lines).finish_non_exhaustive()
    }
}

impl Far {
    /// One that is laid out as `l` now.
    pub fn new(maker: &Rc<Maker>, of: Paragraph, l: Layout) -> Self {
        let id = maker.names.get();
        maker.names.set(id + 1);
        let l = maker.keep_near(id, l);
        let (size, natural, truncated) = (l.size, l.natural, l.truncated);
        Self { maker: maker.clone(), id, of, size, natural, truncated, lines: l.lines.clone() }
    }

    pub fn is_of(&self, text: &str, how: &Rc<TextRequest>) -> bool {
        matches!(&self.of, Paragraph::Plain(t, h) if Rc::ptr_eq(h, how) && **t == *text)
    }

    pub fn layout(&self) -> Rc<Layout> {
        let known = self.maker.near.borrow_mut().get(self.id, |_| true);
        known.unwrap_or_else(|| self.maker.keep_near(self.id, self.of.lay_out(&self.maker)))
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

    fn link_at(&self, p: Point) -> Option<Rc<str>> {
        self.layout().link_at(p)
    }

    fn objects(&self) -> Vec<(usize, Rect)> {
        self.layout().objects()
    }

    fn ink(&self) -> Rect {
        self.layout().ink()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
