//! What the painter does once nothing moves any more.

use super::Painter;
use super::glyphs::Glyphs;

impl Painter {
    /// Between paints: frees what the last one did without, and has Rune do the same. Its own rest would also free the
    /// memory of all commands, and each frame of the next popup had the kernel map it again.
    pub fn rest(&mut self) {
        self.parts.images.rest(&self.gpu);
        self.parts.lists.rest();
        self.parts.shaders.rest();
        self.scene.rest();
        self.parts.quads.rest();
        let glyphs = self.text.rest();
        if glyphs {
            self.parts.glyphs = Glyphs::new(&self.gpu);
        }
        if self.parts.masks.rest(&self.gpu) || glyphs {
            self.parts.quads.forget_scene();
        }
        self.parts.glyphs.forget_pages();
        self.renderer.shrink_idle_text_textures();
        self.taken = None;
        rune_core::rest_hooks::run_thread_trim_hooks();
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use dux_scene::*;

    #[derive(Debug)]
    struct Once(std::cell::RefCell<Option<std::sync::Arc<Pixels>>>);

    impl Picture for Once {
        fn size(&self) -> (u32, u32) {
            (8, 8)
        }
        fn pixels(&self) -> Option<std::sync::Arc<Pixels>> {
            self.0.borrow().clone()
        }
        fn uploaded(&self) -> bool {
            self.0.take().is_some()
        }
    }

    #[test]
    fn a_lost_gpu_is_replaced() {
        let off = crate::Offscreen::default();
        let pixels = Pixels { width: 8, height: 8, rgba: [90, 0, 0, 255].repeat(64).into() };
        let layout = off.text().layout(&TextRequest::new("Text", Default::default()));
        let cmds = vec![
            Cmd::from(ImageCmd {
                source: TextureSource::Pixels(Rc::new(pixels)),
                src: Rect::new(0.0, 0.0, 8.0, 8.0),
                dst: Rect::new(0.0, 0.0, 40.0, 20.0),
                radii: [3.0; 4],
                sampling: Default::default(),
                tint: Color::WHITE,
            }),
            Cmd::from(TextCmd {
                layout,
                origin: Point::new(2.0, 2.0),
                color: Color::WHITE,
                style: TextStyleEffect::Normal,
                render: TextRender::Qt,
                selection: None,
            }),
        ];
        let frame = Frame { list: Rc::new(DisplayList { cmds }), size: Size::new(80.0, 40.0), clear: Color::BLACK };
        let first = off.render(&frame, 1.0).unwrap();
        off.lose_gpu();
        assert!(off.render(&frame, 1.0).unwrap().rgba == first.rgba);
        assert_eq!(off.times_lost(), 1);
    }

    #[test]
    fn rune_has_nothing_to_do_without_new_glyphs() {
        let off = crate::Offscreen::default();
        let frame = |text: &str, width: f64| {
            let text = TextCmd {
                layout: off.text().layout(&TextRequest::new(text, Default::default())),
                origin: Point::new(2.0, 2.0),
                color: Color::WHITE,
                style: TextStyleEffect::Normal,
                // Rune has these on all systems.
                render: TextRender::Native,
                selection: None,
            };
            let list = Rc::new(DisplayList { cmds: vec![Cmd::from(text)] });
            Frame { list, size: Size::new(width, 40.0), clear: Color::BLACK }
        };
        let drawn = |text: &str, width: f64| {
            let pixels = off.render(&frame(text, width), 1.0).unwrap();
            (off.with(|p| p.renderer.prepare_seq()).unwrap(), pixels)
        };
        (0..3).for_each(|_| drop(drawn("Text", 80.0)));
        let settled = drawn("Text", 80.0);
        let again = drawn("Text", 80.0);
        assert!(again.0 == settled.0 && again.1.rgba == settled.1.rgba);
        let new = drawn("Quay", 80.0);
        assert!(new.0 > again.0);
        assert!(new.1.rgba == crate::Offscreen::default().render(&frame("Quay", 80.0), 1.0).unwrap().rgba);
        let wider = drawn("Quay", 90.0);
        off.rest();
        let rested = drawn("Quay", 90.0);
        assert!(rested.0 > wider.0 && rested.1.rgba == wider.1.rgba);
    }

    #[test]
    fn a_picture_that_was_let_go_stays_while_it_is_there() {
        let off = crate::Offscreen::default();
        let pixels = Pixels { width: 8, height: 8, rgba: vec![255; 256].into() };
        let picture = Rc::new(Once(std::cell::RefCell::new(Some(pixels.into()))));
        let frame =
            |cmds| Frame { list: Rc::new(DisplayList { cmds }), size: Size::new(8.0, 8.0), clear: Color::BLACK };
        let all = Rect::new(0.0, 0.0, 8.0, 8.0);
        let shown = || {
            frame(vec![Cmd::from(ImageCmd {
                source: TextureSource::Picture(picture.clone()),
                src: all,
                dst: all,
                radii: [0.0; 4],
                sampling: Default::default(),
                tint: Color::WHITE,
            })])
        };
        let empty = frame(Vec::new());
        let first = off.render(&shown(), 1.0).unwrap();
        // It may be wanted with mipmaps as well.
        assert!(first.rgba.iter().all(|v| *v == 255) && picture.pixels().is_some());
        for _ in 0..3 {
            off.render(&shown(), 1.0).unwrap();
        }
        assert!(picture.pixels().is_none());
        for _ in 0..300 {
            off.render(&empty, 1.0).unwrap();
        }
        off.rest();
        assert!(off.render(&shown(), 1.0).unwrap().rgba == first.rgba);
        drop(picture);
        off.render(&empty, 1.0).unwrap();
        off.render(&empty, 1.0).unwrap();
        assert_eq!(off.with(|p| p.parts.images.pixels.len()).unwrap(), 0);
    }

    #[test]
    fn rest_changes_no_picture_and_frees_what_is_gone() {
        let off = crate::Offscreen::default();
        let pixels = |v: u8| Rc::new(Pixels { width: 64, height: 64, rgba: vec![v; 64 * 64 * 4].into() });
        let (kept, gone) = (pixels(200), pixels(90));
        let frame = |images: &[&Rc<Pixels>], sizes: std::ops::Range<u32>| {
            let place = |i: usize, w: f64| Rect::new(i as f64 * 64.0, 0.0, w, w);
            let image = |(i, p): (usize, &&Rc<Pixels>)| {
                Cmd::from(ImageCmd {
                    source: TextureSource::Pixels((*p).clone()),
                    src: place(0, 64.0),
                    dst: place(i, 64.0),
                    radii: [0.0; 4],
                    sampling: Default::default(),
                    tint: Color::WHITE,
                })
            };
            // Curves of many sizes, for the texture of masks to grow.
            let blob = |r: u32| {
                let (r, p) = (f64::from(r), |x: f64, y: f64| Point::new(x, y));
                let path = Path(vec![PathEl::Move(p(0.0, 0.0)), PathEl::Quad(p(r, 0.0), p(r, r)), PathEl::Close]);
                let fill = Some((Paint::Solid(Color::WHITE), FillRule::NonZero));
                Cmd::from(PathCmd { path: Rc::new(path), fill, stroke: None, antialias: true })
            };
            let word = |px: u32| {
                let font = FontSpec { pixel_size: px as f32, ..Default::default() };
                Cmd::from(TextCmd {
                    layout: off.text().layout(&TextRequest::new("Rest", font)),
                    origin: Point::new(f64::from(px), 100.0),
                    color: Color::WHITE,
                    style: TextStyleEffect::Normal,
                    render: TextRender::Qt,
                    selection: None,
                })
            };
            let shapes = sizes.clone().map(blob).chain(sizes.map(word));
            let cmds = images.iter().enumerate().map(image).chain(shapes).collect();
            Frame { list: Rc::new(DisplayList { cmds }), size: Size::new(300.0, 300.0), clear: Color::BLACK }
        };
        let last = frame(&[&kept], 40..50);
        off.render(&frame(&[&kept, &gone], 20..110), 1.0).unwrap();
        let before = off.render(&last, 1.0).unwrap();
        let count = |p: &mut Painter| (p.parts.images.pixels.len(), p.parts.masks.shelves.size().1);
        let held = off.with(|p| count(p)).unwrap();
        off.rest();
        let rested = off.with(|p| count(p)).unwrap();
        assert!(held.0 == 2 && held.1 > 256 && rested == (1, 0), "{held:?} {rested:?}");
        assert!(off.render(&last, 1.0).unwrap().rgba == before.rgba);
        off.rest();
        assert!(off.render(&last, 1.0).unwrap().rgba == before.rgba);
    }

    /// A shell draws for weeks. Blurs, copies for mipmaps and groups each have a pass of their own.
    #[test]
    fn frames_leave_nothing_behind() {
        let off = crate::Offscreen::default();
        let all = Rect::new(0.0, 0.0, 64.0, 64.0);
        let boxed = |red: f32| {
            let fill = Paint::Solid(Color::rgba(red, 0.5, 0.5, 1.0));
            let border_color = Color::WHITE;
            Cmd::from(RectCmd { rect: all, radii: [9.0; 4], fill, border: 2.0, border_color, antialias: true })
        };
        let list = |cmds| Rc::new(DisplayList { cmds });
        let texture = |id: u64, n: u64| TextureDef {
            id: TextureId(id),
            list: list(vec![boxed((n % 9) as f32 / 9.0)]),
            source_rect: all,
            size: None,
            mipmap: true,
            samples: 0,
            revision: n,
        };
        // Of a window that is covered, a frame is prepared but never shown.
        let held = |n: u64, shown: bool| {
            let blurred = EffectCmd { blur: 24.0, ..EffectCmd::new(TextureSource::Texture(TextureId(1)), all) };
            let faint = Cmd::Save { transform: Affine::IDENTITY, opacity: 0.5 };
            let group = Cmd::Group(list(vec![boxed(0.1), boxed(0.9)]));
            let cmds = vec![Cmd::from(texture(1, n)), Cmd::from(blurred), faint, group, Cmd::Restore];
            let frame = Frame { list: list(cmds), size: Size::new(64.0, 64.0), clear: Color::BLACK };
            if shown {
                off.render(&frame, 1.0).unwrap();
            }
            off.with(|p| {
                if !shown {
                    p.prepare(&frame, 1.0, (64, 64));
                    p.draw(None, |_| {});
                }
                (p.scene.spares(), p.parts.images.pixels.len())
            })
            .unwrap()
        };
        for shown in [true, false] {
            let all: Vec<_> = (0..60).map(|n| held(n, shown)).collect();
            assert_eq!(all[59], all[4], "shown: {shown}");
        }
        off.rest();
        assert_eq!(off.with(|p| p.scene.spares()).unwrap(), [0; 3]);
    }

    /// A clip or a blend mode of a canvas has textures with new names in each paint.
    #[test]
    fn a_texture_defined_once_is_used_again() {
        let off = crate::Offscreen::default();
        let all = Rect::new(0.0, 0.0, 32.0, 32.0);
        let list = |cmds| Rc::new(DisplayList { cmds });
        let define = |id: u64, cmds| {
            let (id, revision) = (TextureId(id), TextureDef::ONCE);
            Cmd::from(TextureDef {
                id,
                list: list(cmds),
                source_rect: all,
                size: None,
                mipmap: false,
                samples: 0,
                revision,
            })
        };
        let show = |id: u64, x: f64| {
            let source = TextureSource::Texture(TextureId(id));
            let (src, dst) = (Rect::default(), all.translate(x, 0.0));
            Cmd::from(ImageCmd { source, src, dst, radii: [0.0; 4], sampling: Sampling::default(), tint: Color::WHITE })
        };
        let fill = |c: Color| {
            let (fill, border_color) = (Paint::Solid(c), Color::TRANSPARENT);
            Cmd::from(RectCmd { rect: all, radii: [0.0; 4], fill, border: 0.0, border_color, antialias: false })
        };
        // One that is still shown keeps its own.
        let kept = [define(1, vec![fill(Color::from_u8(9, 8, 7, 255))]), show(1, 64.0)];
        let mut last = None;
        for n in 0..300_u64 {
            let ids = 2 + n * 3;
            let colour = Color::from_u8((n % 200) as u8, 50, 0, 255);
            let inner = define(ids, vec![fill(colour)]);
            let mut cmds = vec![define(ids + 1, vec![inner, show(ids, 0.0)]), show(ids + 1, 0.0)];
            cmds.extend([define(ids + 2, vec![fill(Color::WHITE)]), show(ids + 2, 32.0)]);
            cmds.extend(kept.clone());
            let frame = Frame { list: list(cmds), size: Size::new(96.0, 32.0), clear: Color::BLACK };
            let px = off.render(&frame, 1.0).unwrap();
            let at = |x: usize| <[u8; 4]>::try_from(&px.rgba[x * 4..x * 4 + 4]).unwrap();
            assert_eq!([at(5), at(40), at(70)], [[(n % 200) as u8, 50, 0, 255], [255; 4], [9, 8, 7, 255]]);
            // The one before is held by whoever shows it until the next is there.
            last = Some(frame);
            let (made, there) = off.with(|p| (p.parts.images.targets_made, p.parts.images.drawn())).unwrap();
            assert!(made <= 10 && there <= 10, "{made} made, {there} there after {n}");
        }
        drop(last);
    }
}
