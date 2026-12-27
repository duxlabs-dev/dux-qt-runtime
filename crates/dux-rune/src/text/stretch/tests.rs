use std::rc::Rc;

use super::*;
use crate::Offscreen;
use dux_scene::*;

const SIDE: f64 = 160.0;

struct Scene {
    off: Offscreen,
    layouts: Vec<Rc<dyn TextLayout>>,
}

impl Scene {
    fn new() -> Self {
        let (off, dir) = (Offscreen::default(), crate::text::tests::font_dir());
        off.text().add_font_file(&dir.join("google-sans-flex/GoogleSansFlex.ttf")).unwrap();
        let font =
            |size| FontSpec { families: vec!["Google Sans Flex".into()], pixel_size: size, ..Default::default() };
        let layouts = [("Launch a program", 14.0), ("Settings", 20.0), ("Settings", 20.0)]
            .map(|(t, size)| off.text().layout(&TextRequest::new(t, font(size))));
        Self { off, layouts: layouts.into() }
    }

    fn list(&self, zoom: f64) -> Rc<DisplayList> {
        let half = SIDE / 2.0;
        let m = Affine::translate(half, half)
            .then_inner(Affine::scale(zoom, zoom))
            .then_inner(Affine::translate(-half, -half));
        let texts = self.layouts.iter().enumerate().map(|(i, l)| {
            Cmd::from(TextCmd {
                layout: l.clone(),
                origin: Point::new(20.0, 30.0 + 30.0 * i as f64),
                color: Color::BLACK,
                style: TextStyleEffect::Normal,
                render: TextRender::Qt,
                selection: None,
            })
        });
        let mut cmds = vec![Cmd::Save { transform: m, opacity: 1.0 }];
        cmds.extend(texts);
        cmds.push(Cmd::Restore);
        Rc::new(DisplayList { cmds })
    }

    fn frame(list: Rc<DisplayList>) -> Frame {
        Frame { list, size: Size::new(SIDE, SIDE), clear: Color::rgba(1.0, 1.0, 1.0, 1.0) }
    }

    /// What a window shows of it first.
    fn first(&self, list: Rc<DisplayList>) -> Vec<u8> {
        self.off.with(|p| p.picture(&Self::frame(list), 1.0, false)).unwrap().unwrap().rgba.into_vec()
    }

    fn at(&self, zoom: f64) -> Vec<u8> {
        self.first(self.list(zoom))
    }

    fn masks(&self) -> usize {
        self.off.with(|p| p.text.masks()).unwrap()
    }

    fn restless(&self) -> bool {
        self.off.with(|p| p.restless()).unwrap()
    }
}

/// The mean difference of the pixels that differ from the background in either.
fn off_by(a: &[u8], b: &[u8]) -> f64 {
    let all = a.iter().zip(b).filter(|(a, b)| **a < 255 || **b < 255).map(|(a, b)| f64::from(a.abs_diff(*b)));
    let (n, sum) = all.fold((0.0, 0.0), |(n, sum), d| (n + 1.0, sum + d));
    sum / n
}

#[test]
fn a_text_rests_in_the_scales_it_had_before() {
    let s = Scales::default();
    // A text that never moves, and one that shows in two scales at once.
    assert!(!s.moving(2.0, 7) && !s.moving(2.0, 7) && !s.moving(2.0, 8));
    assert!(s.moving(1.0, 8));
    // Twice in one paint is still new.
    assert!(s.moving(1.0, 8) && !s.moving(1.0, 9) && !s.moving(2.0, 9));
    assert!((10..30).all(|now| s.moving(f64::from(now) / 7.0, now)));
    assert!(!s.moving(29.0 / 7.0, 30));
}

#[test]
fn masks_are_enlarged_little_and_shrunk_to_half_at_most() {
    assert_eq!([0.7, 0.99, 1.0, 1.05, 1.25].map(|k| nearest(k, 1.0)), [1.0; 5]);
    assert_eq!([0.6, 1.3, 2.5, 2.6].map(|k| nearest(k, 1.0)), [0.5, 2.0, 2.0, 4.0]);
    assert_eq!([1.8, 0.9].map(|k| nearest(k, 2.0)), [2.0, 1.0]);
}

#[test]
fn it_is_exact_once_the_scale_stays() {
    let s = Scene::new();
    s.at(0.8);
    for zoom in [0.85, 0.93, 1.04, 1.4, 0.55] {
        let moving = s.at(zoom);
        assert!(s.restless(), "{zoom}");
        let still = s.at(zoom);
        assert!(!s.restless() && still == Scene::new().at(zoom), "{zoom}");
        assert!(moving != still, "{zoom} wasn't stretched");
        assert!(s.at(zoom) == still, "{zoom}, again");
    }
    // The window's own scale has the masks that the others are drawn from.
    assert!(s.at(1.0) == Scene::new().at(1.0) && !s.restless());
}

#[test]
fn it_looks_much_the_same_while_it_moves() {
    let s = Scene::new();
    s.at(1.0);
    for zoom in [0.8, 0.87, 0.95, 1.02, 1.1, 1.2] {
        let (exact, beside) = (Scene::new(), Scene::new());
        let aside = Cmd::Save { transform: Affine::translate(0.25, 0.25), opacity: 1.0 };
        let beside =
            beside.first(Rc::new(DisplayList { cmds: vec![aside, Cmd::List(beside.list(zoom)), Cmd::Restore] }));
        let exact = exact.at(zoom);
        let (moving, beside) = (off_by(&s.at(zoom), &exact), off_by(&beside, &exact));
        assert!(moving < beside, "{zoom}: {moving} off, and a quarter of a pixel away {beside}");
    }
}

#[test]
fn a_moving_scale_needs_no_new_glyphs() {
    let s = Scene::new();
    s.at(1.0);
    s.at(0.99);
    let masks = s.masks();
    for i in 0..400 {
        s.at(0.7 + 0.00071 * f64::from(i));
    }
    assert_eq!(s.masks(), masks);
}

#[test]
fn masks_of_sizes_long_gone_go() {
    let s = Scene::new();
    let mut most = 0;
    for i in 0..400 {
        let zoom = 0.7 + 0.00171 * f64::from(i);
        s.at(zoom);
        let still = s.at(zoom);
        most = most.max(s.masks());
        if i % 80 == 79 {
            assert!(still == Scene::new().at(zoom), "{zoom}");
        }
    }
    // Some 25 for each size.
    assert!((2000..=8000).contains(&most), "{most}");
}

#[test]
fn a_texture_that_stays_is_drawn_until_it_is_exact() {
    let texture = |s: &Scene, zoom: f64, revision| {
        let r = Rect::new(0.0, 0.0, SIDE, SIDE);
        let def = TextureDef {
            id: TextureId(1),
            list: s.list(zoom),
            source_rect: r,
            size: None,
            mipmap: false,
            samples: 1,
            revision,
        };
        let img = ImageCmd {
            source: TextureSource::Texture(TextureId(1)),
            src: r,
            dst: r,
            radii: [0.0; 4],
            sampling: Sampling::default(),
            tint: Color::WHITE,
        };
        Rc::new(DisplayList { cmds: vec![Cmd::from(def), Cmd::from(img)] })
    };
    let s = Scene::new();
    s.first(texture(&s, 0.8, 1));
    let moving = s.first(texture(&s, 0.9, 2));
    let still = s.first(texture(&s, 0.9, 2));
    let fresh = Scene::new();
    assert!(moving != still && still == fresh.first(texture(&fresh, 0.9, 2)));
}
