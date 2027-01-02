//! Pixels of small frames. Values marked Qt come from Qt 6's Metal scene graph at scale 1.

mod common;

use std::rc::Rc;

use common::*;
use dux_rune::Offscreen;
use dux_scene::*;

#[test]
fn rects_match_qt() {
    let _one = lock();
    let red = Paint::Linear {
        from: Point::new(70.0, 5.0),
        to: Point::new(70.0, 25.0),
        stops: stops(&[(0.0, 0xffff0000), (1.0, 0x000000ff)]),
        spread: Spread::Pad,
    };
    let s = shoot(
        (200.0, 120.0),
        1.0,
        vec![
            Cmd::from(RectCmd { border: 2.0, border_color: hex(0x800000ff), ..rect(5.0, 5.0, 20.0, 20.0, 0xffff0000) }),
            Cmd::from(rect(30.3, 5.6, 10.0, 10.0, 0xffffffff)),
            Cmd::from(RectCmd { fill: red, ..rect(70.0, 5.0, 20.0, 20.0, 0) }),
            clip(95.4, 5.6, 10.0, 10.0, 0.0),
            Cmd::from(rect(90.0, 0.0, 40.0, 40.0, 0xff00ff00)),
            Cmd::PopClip,
            Cmd::from(RectCmd { border: 1.0, border_color: Color::WHITE, ..rect(115.5, 5.5, 20.0, 20.0, 0xff404040) }),
            save(Affine::translate(145.0, 5.0), 0.5),
            Cmd::from(rect(0.0, 0.0, 20.0, 20.0, 0xffffffff)),
            Cmd::from(rect(0.0, 0.0, 10.0, 10.0, 0xffff0000)),
            Cmd::Restore,
            Cmd::from(RectCmd { antialias: true, ..rect(60.0, 40.0, 20.0, 20.0, 0xffffffff) }),
            Cmd::from(RectCmd { antialias: true, ..rect(90.5, 40.5, 20.0, 20.0, 0xffffffff) }),
            save(turn(45.0, 130.0, 50.0), 1.0),
            Cmd::from(rect(120.0, 40.0, 20.0, 20.0, 0xffffffff)),
            Cmd::Restore,
        ],
    );
    // A translucent border doesn't show the fill below it.
    for (x, want) in [(4, 0), (5, 0x000080), (6, 0x000080), (7, 0xff0000), (24, 0x000080), (25, 0)] {
        s.is(x, 15, want, 1);
    }
    for (x, want) in [(29, 0), (30, 0xffffff), (39, 0xffffff), (40, 0)] {
        s.is(x, 10, want, 0);
    }
    for (y, want) in [(5, 0xf90000), (6, 0xec0000), (15, 0x790000), (24, 0x060000)] {
        s.is(75, y, want, 1);
    }
    for (x, want) in [(94, 0), (95, 0xff00), (104, 0xff00), (105, 0)] {
        s.is(x, 10, want, 0);
    }
    for (y, want) in [(5, 0), (6, 0xff00), (15, 0xff00), (16, 0)] {
        s.is(100, y, want, 0);
    }
    for (x, want) in [(114, 0), (115, 0xffffff), (116, 0x404040), (133, 0x404040), (134, 0xffffff), (135, 0)] {
        s.is(x, 15, want, 0);
    }
    s.is(155, 20, 0x808080, 1);
    s.is(146, 6, 0xbf4040, 1);
    for (x, want) in [(59, 0), (60, 0xffffff), (89, 0), (90, 0x808080), (91, 0xffffff), (110, 0x808080), (111, 0)] {
        s.is(x, 50, want, 1);
    }
    for (x, want) in [(115, 0), (116, 0x999999), (117, 0xffffff), (142, 0xffffff), (143, 0x999999), (144, 0)] {
        s.is(x, 50, want, 24);
    }
}

#[test]
fn hairlines_stay_whole_at_scale_two() {
    let _one = lock();
    let line = |x, y, w, h| Cmd::from(rect(x, y, w, h, 0xffffffff));
    let s = shoot((20.0, 20.0), 2.0, vec![line(3.0, 0.0, 1.0, 20.0), line(8.0, 5.0, 8.0, 0.5)]);
    for (x, want) in [(5, 0), (6, 0xffffff), (7, 0xffffff), (8, 0)] {
        s.is(x, 20, want, 0);
    }
    for (y, want) in [(9, 0), (10, 0xffffff), (11, 0)] {
        s.is(20, y, want, 0);
    }
}

#[test]
fn runes_quad_and_ours_agree() {
    let _one = lock();
    let shapes = || {
        vec![
            Cmd::from(RectCmd {
                border: 2.0,
                border_color: hex(0xff3366ff),
                ..rounded(5.0, 5.0, 40.0, 30.0, 0xffcc8844, 9.0)
            }),
            Cmd::from(RectCmd { radii: [2.0, 12.0, 0.0, 6.0], ..rounded(50.5, 5.25, 40.0, 30.0, 0x80ffffff, 0.0) }),
            Cmd::from(ShadowCmd {
                rect: Rect::new(20.0, 55.0, 60.0, 25.0),
                radii: [8.0; 4],
                color: Color::WHITE,
                offset: Point::new(0.0, 2.0),
                blur: 12.0,
                spread: 1.0,
            }),
        ]
    };
    let direct = shoot((100.0, 100.0), 1.0, shapes());
    // A clip under a slight turn, too large to show, is more than Rune's quad takes.
    let mut ours = vec![save(turn(1.0, 50.0, 50.0), 1.0), clip(-500.0, -500.0, 1100.0, 1100.0, 1.0)];
    ours.extend([save(turn(-1.0, 50.0, 50.0), 1.0)]);
    ours.extend(shapes());
    let turned = shoot((100.0, 100.0), 1.0, ours);
    let mut worst = (0, 0, 0);
    for y in 0..100 {
        for x in 0..100 {
            let (a, b) = (direct.at(x, y), turned.at(x, y));
            let d = a.iter().zip(b).map(|(a, b)| a.abs_diff(b)).max().unwrap();
            worst = worst.max((d, x, y));
        }
    }
    assert!(worst.0 <= 12, "{worst:?}: {:?} {:?}", direct.at(worst.1, worst.2), turned.at(worst.1, worst.2));
}

#[test]
fn a_shadow_turned_by_a_quarter_keeps_its_blur() {
    let _one = lock();
    let shadow = ShadowCmd {
        rect: Rect::new(30.0, 30.0, 40.0, 40.0),
        radii: [0.0; 4],
        color: Color::WHITE,
        offset: Point::default(),
        blur: 20.0,
        spread: 0.0,
    };
    for degrees in [0.0, 90.0, 180.0, 270.0] {
        let s = shoot((100.0, 100.0), 1.0, vec![save(turn(degrees, 50.0, 50.0), 1.0), Cmd::from(shadow.clone())]);
        let [outside, inside] = [25, 50].map(|x| s.at(x, 50)[0]);
        assert!((20..200).contains(&outside) && inside > 220, "{degrees}: {outside} {inside}");
    }
}

#[test]
fn clips_nest_under_transforms() {
    let _one = lock();
    let s = shoot(
        (100.0, 100.0),
        1.0,
        vec![
            clip(10.0, 10.0, 80.0, 80.0, 40.0),
            save(turn(45.0, 50.0, 50.0), 1.0),
            clip(20.0, 20.0, 60.0, 60.0, 10.0),
            Cmd::from(rect(-50.0, -50.0, 200.0, 200.0, 0xffffffff)),
            Cmd::PopClip,
            Cmd::Restore,
            Cmd::from(rect(45.0, 85.0, 10.0, 15.0, 0xffff0000)),
            Cmd::PopClip,
            Cmd::from(rect(0.0, 0.0, 5.0, 5.0, 0xff0000ff)),
        ],
    );
    s.is(50, 50, 0xffffff, 0);
    // Inside the circle, outside the turned square.
    s.is(26, 26, 0, 0);
    // Outside the circle, though the turned square's corner would reach there.
    s.is(8, 50, 0, 0);
    s.is(50, 88, 0xff0000, 0);
    s.is(50, 92, 0, 0);
    s.is(2, 2, 0x0000ff, 0);
}

#[test]
fn images_sample_as_asked() {
    let _one = lock();
    let px = Rc::new(Pixels {
        width: 2,
        height: 2,
        rgba: [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [128, 128, 128, 128]].concat().into(),
    });
    let image = |dst: Rect, src: Rect, smooth, wrap| {
        Cmd::from(ImageCmd {
            source: TextureSource::Pixels(px.clone()),
            src,
            dst,
            radii: [0.0; 4],
            sampling: Sampling { smooth, mipmap: false, wrap_x: wrap, wrap_y: wrap },
            tint: Color::WHITE,
        })
    };
    let whole = Rect::new(0.0, 0.0, 2.0, 2.0);
    let s = shoot(
        (100.0, 60.0),
        1.0,
        vec![
            image(Rect::new(0.0, 0.0, 20.0, 20.0), whole, false, Wrap::Clamp),
            image(Rect::new(30.0, 0.0, 20.0, 20.0), whole, true, Wrap::Clamp),
            image(Rect::new(60.0, 0.0, 40.0, 40.0), Rect::new(0.0, 0.0, 4.0, 4.0), false, Wrap::Repeat),
            image(Rect::new(0.3, 30.0, 20.0, 20.0), whole, false, Wrap::Clamp),
        ],
    );
    for (x, y, want) in [(0, 0, 0xff0000), (9, 9, 0xff0000), (10, 9, 0x00ff00), (9, 10, 0x0000ff), (19, 19, 0x808080)] {
        s.is(x, y, want, 0);
    }
    s.is(30, 0, 0xff0000, 0);
    // Halfway between two texels, without a detour through linear light.
    s.is(39, 0, 0x8c7300, 1);
    for (x, y, want) in [(65, 5, 0xff0000), (75, 5, 0x00ff00), (85, 5, 0xff0000), (95, 35, 0x808080)] {
        s.is(x, y, want, 0);
    }
    s.is(0, 35, 0xff0000, 0);
    s.is(20, 35, 0, 0);
}

#[test]
fn paths_fill_and_stroke() {
    let _one = lock();
    let p = |v: &[(f64, f64)], close: bool| {
        let mut els: Vec<_> = v.iter().map(|(x, y)| PathEl::Line(Point::new(*x, *y))).collect();
        els[0] = PathEl::Move(Point::new(v[0].0, v[0].1));
        els.extend(close.then_some(PathEl::Close));
        Rc::new(Path(els))
    };
    let white = || Paint::Solid(Color::WHITE);
    let line = Stroke {
        width: 4.0,
        cap: Cap::Flat,
        join: Join::Miter,
        miter_limit: 2.0,
        dash: vec![2.0, 1.0],
        dash_offset: 0.0,
    };
    let s = shoot(
        (100.0, 60.0),
        1.0,
        vec![
            Cmd::from(PathCmd {
                path: p(&[(5.0, 5.0), (35.0, 5.0), (35.0, 35.0), (5.0, 35.0)], true),
                fill: Some((white(), FillRule::OddEven)),
                stroke: None,
                antialias: true,
            }),
            Cmd::from(PathCmd {
                path: p(&[(40.0, 10.0), (90.0, 10.0)], false),
                fill: None,
                stroke: Some((white(), line.clone())),
                antialias: true,
            }),
            // Scaled unevenly, a stroke's width is too.
            save(Affine::translate(40.0, 20.0).then_inner(Affine::scale(1.0, 3.0)), 1.0),
            Cmd::from(PathCmd {
                path: p(&[(0.0, 5.0), (50.0, 5.0)], false),
                fill: None,
                stroke: Some((white(), Stroke { dash: Vec::new(), ..line })),
                antialias: true,
            }),
            Cmd::Restore,
        ],
    );
    for (x, y, want) in [(4, 20, 0), (5, 20, 0xffffff), (34, 34, 0xffffff), (35, 20, 0)] {
        s.is(x, y, want, 1);
    }
    for (x, want) in [(40, 0xffffff), (47, 0xffffff), (48, 0), (51, 0), (52, 0xffffff)] {
        s.is(x, 10, want, 1);
    }
    for (y, want) in [(28, 0), (29, 0xffffff), (40, 0xffffff), (41, 0)] {
        s.is(60, y, want, 1);
    }
}

/// Lines have a shader of their own. With a point in the middle they go through the rasterizer, as any other path.
#[test]
fn lines_are_what_the_rasterizer_draws() {
    let _one = lock();
    // The rasterizer's half circles are a little too large.
    for (cap, most) in [(Cap::Flat, 16), (Cap::Square, 16), (Cap::Round, 32)] {
        let shot = |halves: &[f64], transform| {
            let mut cmds = vec![save(transform, 1.0)];
            for n in 0..80_u32 {
                let (col, row) = (f64::from(n % 10), f64::from(n / 10));
                let (x, y, angle) = (30.0 + col * 50.13, 30.0 + row * 50.29, f64::from(n) * 0.37);
                let to = |by: &f64| PathEl::Line(Point::new(x + angle.cos() * 9.0 * by, y + angle.sin() * 9.0 * by));
                let path = [PathEl::Move(Point::new(x, y))].into_iter().chain(halves.iter().map(to)).collect();
                let width = [0.4, 1.0, 2.0, 5.5][n as usize % 4];
                let stroke =
                    Stroke { width, cap, join: Join::Miter, miter_limit: 10.0, dash: Vec::new(), dash_offset: 0.0 };
                let stroke = Some((Paint::Solid(hex(0xc0ffffff)), stroke));
                cmds.push(Cmd::from(PathCmd { path: Rc::new(Path(path)), fill: None, stroke, antialias: true }));
            }
            cmds.push(Cmd::Restore);
            shoot((560.0, 560.0), 1.0, cmds).0.rgba
        };
        for transform in [Affine::IDENTITY, Affine([1.1, 0.2, -0.3, 0.8, 9.0, 0.0])] {
            let (line, path) = (shot(&[2.0], transform), shot(&[1.0, 2.0], transform));
            let worst = line.iter().zip(&path[..]).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(worst <= Some(most), "{cap:?}: {worst:?}");
        }
    }
}

/// Half of it lies on either pixel, and one of them has it. Which one is Qt's choice, by its graphics API.
#[test]
fn thin_lines_on_whole_coordinates() {
    let _one = lock();
    let p = |a: (f64, f64), b: (f64, f64)| {
        let [a, b] = [a, b].map(|(x, y)| Point::new(x, y));
        Rc::new(Path(vec![PathEl::Move(a), PathEl::Line(b)]))
    };
    let line = |path| {
        let stroke = Stroke {
            width: 1.0,
            cap: Cap::Flat,
            join: Join::Miter,
            miter_limit: 2.0,
            dash: Vec::new(),
            dash_offset: 0.0,
        };
        Cmd::from(PathCmd { path, fill: None, stroke: Some((Paint::Solid(Color::WHITE), stroke)), antialias: false })
    };
    let s = shoot((40.0, 40.0), 1.0, vec![line(p((5.0, 10.0), (30.0, 10.0))), line(p((10.0, 15.0), (10.0, 35.0)))]);
    let row = if cfg!(target_os = "macos") { 9 } else { 10 };
    for n in 8..13 {
        s.is(20, n, if n == row { 0xffffff } else { 0 }, 1);
        s.is(n, 25, if n == 9 { 0xffffff } else { 0 }, 1);
    }
}

/// A border one can see through is a ring beside the fill, also round corners and at any width.
#[test]
fn translucent_borders_hide_the_fill() {
    let _one = lock();
    let boxed = |x: f64, border: f64| {
        let r = rounded(x, 5., 40., 30., 0xffff0000, 8.);
        Cmd::from(RectCmd { border, border_color: hex(0x800000ff), ..r })
    };
    let s = shoot((150., 40.), 1., vec![boxed(5., 1.), boxed(55., 2.), boxed(105., 5.)]);
    for (x, width) in [(5, 1), (55, 2), (105, 5)] {
        s.is(x - 1, 20, 0, 0);
        for i in 0..width {
            s.is(x + i, 20, 0x000080, 1);
            s.is(x + 20, 5 + i, 0x000080, 1);
        }
        s.is(x + width, 20, 0xff0000, 1);
        s.is(x + 20, 5 + width, 0xff0000, 1);
    }
    // In the middle of the wide one's corner.
    s.is(109, 9, 0x000080, 1);
}

#[test]
fn vertical_gradient_inside_a_solid_border() {
    let _one = lock();
    let fill = Paint::Linear {
        from: Point::new(0., 0.),
        to: Point::new(0., 20.),
        stops: stops(&[(0., 0xffff0000), (1., 0xff0000ff)]),
        spread: Spread::Pad,
    };
    let panel = RectCmd { fill, border: 2., border_color: Color::WHITE, ..rounded(0., 0., 40., 20., 0, 3.) };
    let s = shoot((40., 20.), 1., vec![Cmd::from(panel)]);
    s.is(20, 0, 0xffffff, 1);
    s.is(20, 4, 0xc60039, 1);
    s.is(20, 15, 0x3900c6, 1);
    s.is(20, 19, 0xffffff, 1);
}

#[test]
fn gradients_have_many_stops() {
    let _one = lock();
    let rainbow = || stops(&[(0.0, 0xffff0000), (0.5, 0xff00ff00), (1.0, 0xff0000ff)]);
    let at = |x: f64, fill| Cmd::from(RectCmd { fill, ..rect(x, 0.0, 40.0, 40.0, 0) });
    let s = shoot(
        (140.0, 40.0),
        1.0,
        vec![
            at(
                0.0,
                Paint::Linear {
                    from: Point::new(0.0, 0.0),
                    to: Point::new(40.0, 0.0),
                    stops: rainbow(),
                    spread: Spread::Pad,
                },
            ),
            at(
                50.0,
                Paint::Radial {
                    center: Point::new(70.0, 20.0),
                    radius: 20.0,
                    focal: Point::new(70.0, 20.0),
                    focal_radius: 0.0,
                    stops: rainbow(),
                    spread: Spread::Pad,
                },
            ),
            at(100.0, Paint::Conical { center: Point::new(120.0, 20.0), angle: 0.0, stops: rainbow() }),
        ],
    );
    s.is(0, 20, 0xf90600, 2);
    s.is(20, 20, 0x00f906, 2);
    s.is(39, 20, 0x0006f9, 2);
    s.is(70, 20, 0xed1200, 2);
    s.is(80, 20, 0x00f20d, 2);
    s.is(51, 1, 0x0000ff, 1);
    // Counter-clockwise from three o'clock: up comes before down.
    s.is(120, 5, 0x827d00, 2);
    s.is(120, 35, 0x007d82, 2);
}

#[test]
fn textures_hold_lists_and_mipmaps() {
    let _one = lock();
    // Stripes a pixel wide, which a mipmap blends to grey.
    let stripes = DisplayList {
        cmds: (0..32).map(|i| Cmd::from(rect(f64::from(i) * 2.0, 0.0, 1.0, 64.0, 0xffffffff))).collect(),
    };
    let id = TextureId(1);
    let def = TextureDef {
        id,
        list: Rc::new(stripes),
        source_rect: Rect::new(0.0, 0.0, 64.0, 64.0),
        size: None,
        mipmap: true,
        samples: 0,
        revision: 1,
    };
    let image = |dst, mipmap| {
        Cmd::from(ImageCmd {
            source: TextureSource::Texture(id),
            src: Rect::new(0.0, 0.0, 64.0, 64.0),
            dst,
            radii: [0.0; 4],
            sampling: Sampling { mipmap, ..Default::default() },
            tint: Color::WHITE,
        })
    };
    let s = shoot(
        (100.0, 64.0),
        1.0,
        vec![
            Cmd::from(def),
            image(Rect::new(0.0, 0.0, 64.0, 64.0), false),
            image(Rect::new(70.0, 0.0, 16.0, 16.0), true),
        ],
    );
    s.is(0, 10, 0xffffff, 0);
    s.is(1, 10, 0, 0);
    s.is(78, 8, 0x808080, 2);
}

#[test]
fn painters_order_holds_across_pipelines() {
    let _one = lock();
    let s = shoot(
        (40.0, 40.0),
        1.0,
        vec![
            Cmd::from(rect(0.0, 0.0, 40.0, 40.0, 0xffff0000)),
            save(turn(45.0, 20.0, 20.0), 1.0),
            Cmd::from(rect(5.0, 5.0, 30.0, 30.0, 0xff00ff00)),
            Cmd::Restore,
            Cmd::from(rect(15.0, 15.0, 10.0, 10.0, 0xff0000ff)),
        ],
    );
    s.is(1, 1, 0xff0000, 0);
    s.is(10, 20, 0x00ff00, 0);
    s.is(20, 20, 0x0000ff, 0);
}

#[test]
fn what_is_missing_is_an_error() {
    let _one = lock();
    let list = DisplayList {
        cmds: vec![Cmd::from(ImageCmd {
            source: TextureSource::External(7),
            src: Rect::new(0.0, 0.0, 1.0, 1.0),
            dst: Rect::new(0.0, 0.0, 1.0, 1.0),
            radii: [0.0; 4],
            sampling: Sampling::default(),
            tint: Color::WHITE,
        })],
    };
    let frame = Frame { list: Rc::new(list), size: Size::new(4.0, 4.0), clear: Color::BLACK };
    assert!(Offscreen::default().render(&frame, 1.0).unwrap_err().contains("texture 7"));
}

#[test]
fn a_whole_texture_fills_at_any_scale() {
    let _one = lock();
    for scale in [1.0, 1.5, 2.0] {
        let id = TextureId(2);
        let half = vec![Cmd::from(rect(10.0, 0.0, 10.0, 20.0, 0xffffffff))];
        let texture = Cmd::from(TextureDef {
            id,
            list: Rc::new(DisplayList { cmds: half }),
            source_rect: Rect::new(0.0, 0.0, 20.0, 20.0),
            size: None,
            mipmap: false,
            samples: 0,
            revision: 1,
        });
        let image = Cmd::from(ImageCmd {
            source: TextureSource::Texture(id),
            src: Rect::default(),
            dst: Rect::new(0.0, 0.0, 20.0, 20.0),
            radii: [0.0; 4],
            sampling: Sampling::default(),
            tint: Color::WHITE,
        });
        let s = shoot((20.0, 20.0), scale, vec![texture, image]);
        let middle = (10.0 * scale) as u32;
        for (x, want) in [(middle - 2, 0), (middle + 1, 0xffffff), (middle * 2 - 1, 0xffffff)] {
            s.is(x, middle, want, 0);
        }
    }
}

/// Boxes drawn together, wherever they are.
#[test]
fn boxes_are_what_each_would_be() {
    let _one = lock();
    let boxes: Vec<(Rect, Color)> = (0..60)
        .map(|i| {
            let (x, y) = (f64::from(i % 10) * 7.0, f64::from(i / 10) * 6.0);
            let soft = if i % 7 == 0 { 0.5 } else { 0.0 };
            (Rect::new(x + soft, y, 9.0, 4.0 + soft), hex([0xffff0000, 0x8000ff00, 0xff3050ff, 0][i as usize % 4]))
        })
        .chain([(Rect::default(), Color::WHITE), (Rect::new(-90.0, 3.0, 9.0, 9.0), Color::WHITE)])
        .collect();
    let single = |(r, c): &(Rect, Color)| {
        Cmd::from(RectCmd { fill: Paint::Solid(*c), antialias: true, ..rect(r.x, r.y, r.w, r.h, 0) })
    };
    let each: Vec<Cmd> = boxes.iter().map(single).collect();
    let all = vec![Cmd::Boxes(Rc::new(boxes))];
    let under = [
        vec![],
        vec![save(Affine::translate(3.0, 2.0), 0.5)],
        vec![save(Affine::scale(1.25, 1.5), 1.0)],
        vec![save(turn(20.0, 30.0, 20.0), 1.0)],
        vec![clip(5.5, 4.0, 50.0, 30.0, 9.0), save(Affine::IDENTITY, 1.0)],
    ];
    for (n, under) in under.into_iter().enumerate() {
        let shot = |cmds: &[Cmd]| {
            let ends =
                under.iter().rev().map(|c| if matches!(c, Cmd::Save { .. }) { Cmd::Restore } else { Cmd::PopClip });
            shoot((80.0, 50.0), 1.0, [&under[..], cmds, &ends.collect::<Vec<_>>()].concat())
        };
        let (one, other) = (shot(&each), shot(&all));
        for (x, y) in (0..80).flat_map(|x| (0..50).map(move |y| (x, y))) {
            assert_eq!(one.at(x, y), other.at(x, y), "case {n} at {x}, {y}");
        }
    }
}
