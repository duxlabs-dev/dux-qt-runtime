//! Whether two display lists draw the same.

use std::rc::Rc;

use crate::{Cmd, DisplayList};

impl DisplayList {
    /// Whether a cached capture can keep its revision. External images still
    /// need invalidation by their producer when their pixels change.
    pub fn same_contents(self: &Rc<Self>, other: &Rc<Self>) -> bool {
        Rc::ptr_eq(self, other)
            || self.cmds.len() == other.cmds.len()
                && self.cmds.iter().zip(&other.cmds).all(|(a, b)| match (a, b) {
                    (Cmd::List(a), Cmd::List(b)) | (Cmd::Group(a), Cmd::Group(b)) => a.same_contents(b),
                    (Cmd::Save { transform: a, opacity: x }, Cmd::Save { transform: b, opacity: y }) => {
                        a == b && x == y
                    }
                    (
                        Cmd::Child { transform: a, opacity: x, list: l },
                        Cmd::Child { transform: b, opacity: y, list: m },
                    ) => a == b && x == y && l.same_contents(m),
                    (Cmd::Restore, Cmd::Restore) | (Cmd::PopClip, Cmd::PopClip) => true,
                    (Cmd::PushClip(a), Cmd::PushClip(b)) => a == b,
                    _ => same_draw(a, b),
                })
    }
}

fn same_draw(a: &Cmd, b: &Cmd) -> bool {
    use crate::TextureSource;
    match (a, b) {
        (Cmd::Texture(a), Cmd::Texture(b)) => a.id == b.id && a.revision == b.revision,
        (Cmd::Image(a), Cmd::Image(b)) => {
            let source = match (&a.source, &b.source) {
                (TextureSource::Texture(a), TextureSource::Texture(b)) => a == b,
                (TextureSource::Pixels(a), TextureSource::Pixels(b)) => Rc::ptr_eq(a, b),
                (TextureSource::Picture(a), TextureSource::Picture(b)) => Rc::ptr_eq(a, b),
                _ => false,
            };
            source
                && a.src == b.src
                && a.dst == b.dst
                && a.radii == b.radii
                && a.sampling == b.sampling
                && a.tint == b.tint
        }
        (Cmd::Path(a), Cmd::Path(b)) => {
            a.antialias == b.antialias && a.fill == b.fill && a.stroke == b.stroke && a.path == b.path
        }
        (Cmd::Text(a), Cmd::Text(b)) => {
            Rc::ptr_eq(&a.layout, &b.layout)
                && a.origin == b.origin
                && a.color == b.color
                && a.style == b.style
                && a.render == b.render
                && a.selection == b.selection
        }
        (Cmd::Shader(a), Cmd::Shader(b)) => {
            a.textures.is_empty()
                && b.textures.is_empty()
                && Rc::ptr_eq(&a.program, &b.program)
                && a.rect == b.rect
                && a.uniforms == b.uniforms
                && a.mesh == b.mesh
                && a.blend == b.blend
        }
        (Cmd::Fragment { rect: a, data: x }, Cmd::Fragment { rect: b, data: y }) => a == b && Rc::ptr_eq(x, y),
        (Cmd::Rect(a), Cmd::Rect(b)) => a == b,
        (Cmd::Boxes(a), Cmd::Boxes(b)) => a == b,
        (Cmd::Shadow(a), Cmd::Shadow(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Paint, Rect, RectCmd, TextureDef, TextureId};

    fn list(cmds: Vec<Cmd>) -> Rc<DisplayList> {
        Rc::new(DisplayList { cmds })
    }

    fn square() -> Rc<DisplayList> {
        list(vec![Cmd::from(RectCmd {
            rect: Rect::new(0., 0., 10., 10.),
            fill: Paint::Solid(Color::BLACK),
            border: 0.,
            border_color: Color::TRANSPARENT,
            radii: [0.; 4],
            antialias: false,
        })])
    }

    #[test]
    fn unchanged_rebuilt_draws_are_the_same() {
        let path = Cmd::from(crate::PathCmd { path: Rc::default(), fill: None, stroke: None, antialias: true });
        assert!(list(vec![path.clone()]).same_contents(&list(vec![path])));
    }

    #[test]
    fn another_texture_revision_is_not_the_same() {
        let texture = |revision| {
            list(vec![Cmd::from(TextureDef {
                id: TextureId(1),
                revision,
                list: square(),
                source_rect: Rect::new(0., 0., 10., 10.),
                size: None,
                mipmap: false,
                samples: 0,
            })])
        };
        let old = texture(1);
        assert!(old.same_contents(&texture(1)));
        assert!(!old.same_contents(&texture(2)));
    }
}
