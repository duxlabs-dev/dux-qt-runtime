//! Lists drawn again from what the paints before kept of them.

mod common;

use std::rc::Rc;

use common::*;
use dux_rune::Offscreen;
use dux_scene::*;

fn list(cmds: Vec<Cmd>) -> Rc<DisplayList> {
    Rc::new(DisplayList { cmds })
}

fn frame(cmds: Vec<Cmd>) -> Frame {
    Frame { list: list(cmds), size: Size::new(200.0, 100.0), clear: Color::BLACK }
}

fn at(x: f64, y: f64, l: &Rc<DisplayList>) -> Vec<Cmd> {
    vec![save(Affine::translate(x, y), 0.9), Cmd::List(l.clone()), Cmd::Restore]
}

fn text(layout: Rc<dyn TextLayout>, origin: Point, color: u32, render: TextRender) -> Cmd {
    let style = TextStyleEffect::Normal;
    Cmd::from(TextCmd { layout, origin, color: hex(color), style, render, selection: None })
}

fn triangle(size: f64) -> Cmd {
    let p = |x, y| Point::new(x, y);
    let path = Path(vec![
        PathEl::Move(p(0.0, 0.0)),
        PathEl::Line(p(size, size / 3.0)),
        PathEl::Line(p(2.0, size)),
        PathEl::Close,
    ]);
    let fill = Some((Paint::Solid(Color::WHITE), FillRule::NonZero));
    Cmd::from(PathCmd { path: Rc::new(path), fill, stroke: None, antialias: true })
}

/// Something of all that is kept: both pipelines, gradients, clips in clips, masks and a list in the list.
fn piece(color: u32) -> Rc<DisplayList> {
    let radial = Paint::Radial {
        center: Point::new(15.0, 15.0),
        radius: 15.0,
        focal: Point::new(12.0, 12.0),
        focal_radius: 0.0,
        stops: stops(&[(0.0, 0xffffffff), (0.5, color), (1.0, 0x00000000)]),
        spread: Spread::Pad,
    };
    let inner = list(vec![Cmd::from(rounded(2.0, 30.0, 12.0, 10.0, color, 3.0)), triangle(9.0)]);
    list(vec![
        Cmd::from(rect(0.0, 0.0, 40.0, 45.0, 0xff303040)),
        Cmd::from(RectCmd { fill: radial, ..rounded(0.0, 0.0, 30.0, 30.0, 0, 5.0) }),
        clip(4.0, 4.0, 30.0, 38.0, 8.0),
        clip(0.0, 6.0, 30.0, 30.0, 12.0),
        Cmd::from(RectCmd { border: 2.0, border_color: hex(0x80ffffff), ..rect(5.0, 5.0, 22.0, 22.0, color) }),
        Cmd::PopClip,
        Cmd::PopClip,
        save(turn(20.0, 25.0, 30.0), 0.8),
        triangle(14.0),
        Cmd::Restore,
        Cmd::List(inner.clone()),
        save(Affine::translate(20.0, 0.0), 0.5),
        Cmd::List(inner),
        Cmd::Restore,
    ])
}

#[track_caller]
fn same(kept: &Offscreen, f: &Frame, what: &str) {
    let (a, b) = (kept.render(f, 1.0).unwrap(), Offscreen::default().render(f, 1.0).unwrap());
    let off = a.rgba.iter().zip(b.rgba.iter()).position(|(a, b)| a != b);
    assert_eq!(off.map(|i| (i / 4 % 200, i / 800)), None, "{what}");
}

#[test]
fn kept_lists_draw_the_same() {
    let _one = lock();
    let kept = Offscreen::default();
    let mut lists = [piece(0xffff4020), piece(0xff20ff40), piece(0xff4060ff)];
    let build = |l: &[Rc<DisplayList>; 3], x: f64| {
        let mut cmds: Vec<_> = (0..3).flat_map(|i| at(5.0 + 50.0 * i as f64 + x, 10.0, &l[i])).collect();
        cmds.push(Cmd::from(rect(0.0, 90.0, 200.0, 4.0, 0xffffffff)));
        frame(cmds)
    };
    for i in 0..4 {
        same(&kept, &build(&lists, 0.0), &format!("still, {i}"));
    }
    for i in 0..4 {
        lists[1] = piece(0xff000000 + 0x3050 * i);
        same(&kept, &build(&lists, 0.0), &format!("one changes, {i}"));
    }
    for i in 0..4 {
        same(&kept, &build(&lists, i as f64 * 0.5), &format!("all move, {i}"));
    }
    // One gone, so that all after it sit elsewhere in the buffers.
    for i in 0..3 {
        same(&kept, &frame(at(105.0, 10.0, &lists[2])), &format!("alone, {i}"));
    }
    // Under a rounded clip, and by itself again.
    for i in 0..3 {
        let cmds = [vec![clip(0.0, 0.0, 90.0, 90.0, 20.0)], at(5.0, 10.0, &lists[0]), vec![Cmd::PopClip]].concat();
        same(&kept, &frame(cmds), &format!("clipped, {i}"));
    }
    // Enough paths to throw the others' masks out.
    for i in 0..60 {
        let cmds = [at(105.0, 10.0, &lists[2]), vec![triangle(90.0 + f64::from(i) * 0.1), triangle(60.5)]].concat();
        let f = frame(cmds);
        kept.render(&f, 4.0).unwrap();
        if i % 20 == 19 {
            same(&kept, &f, &format!("masks, {i}"));
            same(&kept, &f, &format!("masks again, {i}"));
        }
    }
}

/// However long it is drawn, and not much longer.
#[test]
fn a_list_is_kept_while_it_is_drawn() {
    let _one = lock();
    let kept = Offscreen::default();
    let lists = [piece(0xff3366cc), piece(0xffcc6633)];
    // Two windows take turns.
    for i in 0..200 {
        let cost = kept.measure(&frame(at(20.0, 10.0, &lists[i % 2])), 1.0).unwrap();
        assert!(i < 6 || cost.kept > 0, "{i}: {cost:?}");
    }
    let gone = &lists[0];
    assert!(Rc::weak_count(gone) > 0);
    for _ in 0..80 {
        kept.render(&frame(at(20.0, 10.0, &lists[1])), 1.0).unwrap();
    }
    assert_eq!(Rc::weak_count(gone), 0);
}

#[test]
fn a_kept_list_shows_a_textures_new_content() {
    let _one = lock();
    let kept = Offscreen::default();
    let image = ImageCmd {
        source: TextureSource::Texture(TextureId(1)),
        src: Rect::new(0.0, 0.0, 10.0, 10.0),
        dst: Rect::new(0.0, 0.0, 10.0, 10.0),
        radii: [0.0; 4],
        sampling: Sampling::default(),
        tint: Color::WHITE,
    };
    let shows = list(vec![Cmd::from(image)]);
    for (i, (color, size)) in
        [(0xffff0000, 10), (0xffff0000, 10), (0xff00ff00, 10), (0xff0000ff, 20)].iter().enumerate()
    {
        let def = TextureDef {
            id: TextureId(1),
            list: list(vec![Cmd::from(rect(0.0, 0.0, 10.0, 10.0, *color))]),
            source_rect: Rect::new(0.0, 0.0, 10.0, 10.0),
            size: Some((*size, *size)),
            mipmap: false,
            samples: 1,
            revision: i as u64 / 2 + u64::from(*size),
        };
        let s = Shot(kept.render(&frame(vec![Cmd::from(def), Cmd::List(shows.clone())]), 1.0).unwrap());
        s.is(5, 5, color & 0xffffff, 0);
    }
}

/// Two boxes over a white card, as a ClippingRectangle has them. The colours are Qt's.
#[test]
fn a_group_fades_as_one() {
    let _one = lock();
    let off = Offscreen::default();
    let card = list(vec![
        clip(0.0, 0.0, 90.0, 80.0, 16.0),
        Cmd::from(rect(0.0, 0.0, 90.0, 80.0, 0xffffffff)),
        Cmd::from(rect(-10.0, 10.0, 60.0, 40.0, 0xffff0000)),
        Cmd::from(rect(30.0, 30.0, 70.0, 60.0, 0xff0000ff)),
        Cmd::PopClip,
    ]);
    let faded = |opacity: f32, by: f64| {
        let mut f = frame(vec![
            Cmd::from(rect(0.0, 40.0, 200.0, 20.0, 0xffffff00)),
            save(Affine::translate(100.0 + by, 10.0), opacity),
            Cmd::Group(card.clone()),
            Cmd::Restore,
        ]);
        f.clear = hex(0xff202030);
        f
    };
    let shot = Shot(off.render(&faded(0.5, 0.0), 1.0).unwrap());
    for (x, y, want) in [(150, 75, 0x101097), (110, 45, 0xff8000), (138, 45, 0x808080), (170, 80, 0x101097)] {
        shot.is(x, y, want, 1);
    }
    shot.is(100, 10, 0x202030, 0);
    assert_eq!(off.measure(&faded(0.5, 0.0), 1.0).unwrap().passes, 2);

    // Not faded, it is a list like others, and is kept again after it was.
    for i in 0..3 {
        same(&off, &faded(0.3, 0.0), &format!("faded, {i}"));
    }
    for i in 0..4 {
        same(&off, &faded(1.0, 0.0), &format!("whole, {i}"));
    }
    let cost = off.measure(&faded(1.0, 0.0), 1.0).unwrap();
    assert!(cost.passes == 1 && cost.kept >= 3, "{cost:?}");
    // All of it out of sight.
    assert_eq!(off.measure(&faded(0.5, 150.0), 1.0).unwrap().passes, 1);
}

/// Lists that go about under clips that come and go, by whole pixels and by parts of them.
#[test]
fn moved_lists_draw_the_same() {
    let _one = lock();
    let kept = Offscreen::default();
    let mut seed = 5u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from((seed >> 16) % n)
    };
    let inner = [piece(0xffff4020), piece(0xff20ff40)];
    let content = list((0..2).flat_map(|i| at(4.0 + 50.0 * i as f64, 3.0, &inner[i])).collect());
    let mut took = 0;
    for run in 0..12 {
        let (dx, dy) = ([0.0, 1.0, -3.0, 0.5][next(4) as usize], [2.0, -1.0, 5.0, 0.0][next(4) as usize]);
        // Parts of a piece reach out of its corner.
        let (x, y) = (30.0 + next(16), 14.0 + next(12));
        let around = match run % 7 {
            0 | 4 => None,
            1 => Some(clip(20.0, 5.0, 130.0, 70.0, 0.0)),
            2 => Some(clip(10.0, 10.0, 150.0, 60.0, 25.0)),
            3 => Some(clip(20.5, 5.5, 130.0, 70.0, 12.0)),
            // Rune can't clip to these.
            _ => Some(save(turn(100.0, 50.0, 8.0), 1.0)),
        };
        for i in 0..5 {
            let mut cmds = Vec::new();
            match &around {
                Some(Cmd::Save { transform, .. }) => {
                    cmds.push(save(*transform, 1.0));
                    cmds.push(clip(20.0, 5.0, 130.0, 80.0, 10.0));
                    cmds.push(save(transform.inverse().unwrap(), 1.0));
                }
                clip => cmds.extend(clip.clone()),
            }
            cmds.extend(at(x + dx * f64::from(i), y + dy * f64::from(i), &content));
            match &around {
                Some(Cmd::Save { .. }) => cmds.extend([Cmd::Restore, Cmd::PopClip, Cmd::Restore]),
                Some(_) => cmds.push(Cmd::PopClip),
                None => {}
            }
            let f = frame(cmds);
            if i % 2 == 0 {
                same(&kept, &f, &format!("run {run}, {i}"));
            } else {
                kept.render(&f, 1.0).unwrap();
            }
            took += usize::from(i == 4 && kept.measure(&f, 1.0).unwrap().kept > 0);
        }
    }
    assert!(took >= 6, "{took} of 12");
}

/// Long texts and rows of them, which the window cuts, while they scroll and a row in them changes.
/// As when a flick runs out, or a popup grows: nothing that was drawn fits, and most of it is out of sight.
#[test]
fn gliding_lists_draw_the_same() {
    let _one = lock();
    let kept = Offscreen::default();
    let engine = kept.text();
    let label = |i: usize| {
        let font = FontSpec { pixel_size: 11.0, ..Default::default() };
        let layout = engine.layout(&TextRequest::new(&*format!("Row {i}"), font));
        text(layout, Point::new(44.0, 4.0), 0xffffffff, TextRender::Qt)
    };
    let colors = [0xffff4020, 0xff20ff40, 0xff4060ff];
    let rows = (0..12).map(|i| {
        let row = list(vec![Cmd::List(piece(colors[i % 3])), label(i), Cmd::Group(list(vec![triangle(12.0)]))]);
        Cmd::Child { transform: Affine::translate(5.0, i as f64 * 50.0), opacity: 0.9, list: row }
    });
    let page = list(rows.collect());
    for (i, zoom) in [1.0, 1.0, 1.0, 1.25, 1.0, 1.5, 1.5].into_iter().enumerate() {
        for step in 0..4 {
            let y = (i * 4 + step) as f64 * -17.3;
            let at = Affine::translate(0.3, y).then_inner(Affine::scale(zoom, zoom));
            let cmds = vec![clip(0.0, 8.0, 150.0, 80.0, 6.0), save(at, 1.0), Cmd::List(page.clone()), Cmd::Restore];
            let f = frame([cmds, vec![Cmd::PopClip]].concat());
            // A text whose scale changes is stretched for a while.
            if zoom == 1.0 && i != 4 {
                same(&kept, &f, &format!("{i} {step}"));
            } else {
                kept.render(&f, 1.0).unwrap();
            }
        }
    }
}

#[test]
fn scrolled_texts_draw_the_same() {
    let _one = lock();
    let kept = Offscreen::default();
    let engine = kept.text();
    let font = |underline| FontSpec { underline, pixel_size: 7.0, ..FontSpec::default() };
    let words = |from: usize, n: usize| (from..from + n).map(|i| format!("word{}", i * 37 % 1000)).collect::<Vec<_>>();
    let mut long = TextRequest::new(words(0, 400).join(" "), font(false));
    (long.width, long.wrap) = (Some(170.0), TextWrap::Word);
    let span = |range, underline, background| TextSpan {
        range,
        font: font(underline),
        color: Some(hex(0xffff8040)),
        background,
        link: None,
        rise: 0.0,
        object: None,
    };
    long.spans = vec![span(300..500, true, None), span(700..820, false, Some(hex(0xff205080)))];
    let long = engine.layout(&long);
    let row = |n: usize| {
        let mut r = TextRequest::new(words(n * 11, 14).join(" "), font(false));
        (r.width, r.wrap) = (Some(170.0), TextWrap::Word);
        engine.layout(&r)
    };
    let mut rows: Vec<_> = (0..40).map(row).collect();
    let (mut took, mut y) = (0, 0.0);
    for i in 0..40u32 {
        y += [3.0, 3.0, 1.0, 0.5, 7.0][i as usize / 8];
        let render = if i / 8 % 2 == 0 { TextRender::Qt } else { TextRender::Native };
        let color = if i % 16 < 12 { 0xffffffff } else { 0x80ffff00 };
        rows[5 + i as usize / 8] = row(100 + i as usize);
        let mut content = vec![text(long.clone(), Point::new(3.0, 0.0), color, render)];
        let mut top = -20.0;
        content.push(save(Affine::translate(0.0, 20.0), 1.0));
        for r in rows.iter().filter(|_| i % 2 == 1) {
            content.push(text(r.clone(), Point::new(3.0, top), color, render));
            top += r.size().h;
        }
        content.push(Cmd::Restore);
        let clip = clip(10.0, 10.0, 180.0, 80.0, if i % 3 == 0 { 12.0 } else { 0.0 });
        let f = frame([vec![clip], at(10.0, -y, &list(content)), vec![Cmd::PopClip]].concat());
        if i % 4 == 3 {
            same(&kept, &f, &format!("{i}"));
        } else {
            let cost = kept.measure(&f, 1.0).unwrap();
            took += usize::from(cost.kept > 0);
        }
    }
    // Steps of half a pixel and new colours take turns with those by whole ones. Only lines of the long text are kept,
    // as short ones are drawn again by their glyphs. How many lines that are in sight depends on the font.
    assert!(took >= 5, "{took} of 30");
}

/// A list with enough in it to stay on the GPU, under what else a window has, while it goes to and fro.
#[test]
fn large_lists_draw_the_same_wherever_they_are() {
    let _one = lock();
    let kept = Offscreen::default();
    let engine = kept.text();
    let font = |px| FontSpec { pixel_size: px, ..FontSpec::default() };
    let word = |i: usize, color: u32| {
        let layout = engine.layout(&TextRequest::new(format!("w{}", i * 37 % 1000), font(6.0 + (i % 3) as f32)));
        text(layout, Point::new((i % 12 * 30) as f64, (i / 12 * 11) as f64), color, TextRender::Qt)
    };
    // Backgrounds, one of them large and opaque, words, and what Rune or the clips have a part in.
    let sheet = |seed: usize| {
        let mut cmds = vec![Cmd::from(rect(-20.0, 40.0, 400.0, 90.0, 0xff203050))];
        for i in 0..200 {
            let (x, y) = ((i % 12 * 30) as f64, (i / 12 * 11) as f64);
            match (i + seed) % 5 {
                0 => cmds.push(Cmd::from(rect(x, y, 25.0, 9.0, 0xff000000 | (i as u32 * 0x31415) & 0xffffff))),
                1 => cmds.push(Cmd::from(rounded(x, y, 25.0, 9.0, 0x90ff8040, 3.0))),
                2 if i % 7 == 0 => cmds.extend([
                    clip(x, y, 20.0, 10.0, 4.0),
                    Cmd::from(rect(x, y, 30.0, 30.0, 0xff80ff80)),
                    word(i, 0xff000000),
                    Cmd::PopClip,
                ]),
                _ => {}
            }
            cmds.push(word(i, if i % 9 == 0 { 0x80ffff00 } else { 0xffffffff }));
        }
        list(cmds)
    };
    let mut content = sheet(0);
    let row = list((0..40).map(|i| word(i, 0xffffffff)).collect());
    let (mut x, mut y) = (0.0, 0.0);
    let mut kept_most = 0;
    for i in 0..60u32 {
        // Down, back up, across, by both, by nothing, by half a pixel and far away.
        let (dx, dy) = [(0.0, -7.0), (0.0, 5.0), (-9.0, 0.0), (4.0, -3.0), (0.0, 0.0), (0.0, -0.5), (0.0, -90.0)]
            [i as usize / 6 % 7];
        (x, y) = (x + dx, if i == 45 { 0.0 } else { y + dy });
        if i == 30 {
            content = sheet(1);
        }
        let radius = if i % 20 > 16 { 12.0 } else { 0.0 };
        let inner = list(vec![save(Affine::translate(x, y), 1.0), Cmd::List(content.clone()), Cmd::Restore]);
        let mut cmds = vec![Cmd::from(rect(0.0, 0.0, 200.0, 100.0, 0xff102010))];
        cmds.extend([clip(10.0, 10.0, 170.0, 75.0, radius), Cmd::List(inner), Cmd::PopClip]);
        cmds.extend(at(5.0, f64::from(i / 8) * 10.0 - 15.0, &row));
        let f = frame(cmds);
        // What is around it stays every third time, and is then kept itself.
        for n in 0..1 + usize::from(i % 3 == 0) * 2 {
            same(&kept, &f, &format!("{i} {n}"));
        }
        let cost = kept.measure(&f, 1.0).unwrap();
        kept_most = kept_most.max(cost.kept);
    }
    assert!(kept_most > 300, "{kept_most}");
}

/// Only what comes into view is made anew in a list that scrolls.
#[test]
fn scrolled_rows_are_kept() {
    let _one = lock();
    for (x, width) in [(0.0, 180.0), (-5.0, 200.0)] {
        scroll_rows(x, width);
    }
}

fn scroll_rows(x: f64, width: f64) {
    let kept = Offscreen::default();
    let rows: Vec<_> =
        (0..30).map(|i| list(vec![Cmd::from(rect(x, 0.0, width, 9.0, 0xff000000 + i * 0x1234))])).collect();
    let scrolled = |y: f64| {
        let content = rows.iter().enumerate().flat_map(|(i, l)| at(0.0, 10.0 * i as f64, l)).collect();
        frame([vec![clip(10.0, 10.0, 180.0, 80.0, 0.0)], at(10.0, -y, &list(content)), vec![Cmd::PopClip]].concat())
    };
    for i in 0..3 {
        same(&kept, &scrolled(f64::from(i) * 3.0), &format!("{i}"));
    }
    let cost = kept.measure(&scrolled(12.0), 1.0).unwrap();
    assert!(cost.kept >= 6 && cost.drawn <= 9, "{} of {}", cost.kept, cost.drawn);
}

/// Rows that slid in from below the round corners of a window are kept like those that were there.
#[test]
fn rows_are_kept_under_round_corners() {
    let _one = lock();
    let (shows, counts) = (Offscreen::default(), Offscreen::default());
    let row = |i: u32| {
        let shade = 0xff000000 + i * 0x1234;
        list(vec![Cmd::from(rect(0.0, 0.0, 200.0, 20.0, shade)), Cmd::from(rounded(4.0, 4.0, 12.0, 12.0, !shade, 6.0))])
    };
    let rows: Vec<_> = (0..40).map(row).collect();
    let mut shown = (0..0, Rc::default());
    let mut costs = Vec::new();
    for y in (0..300).step_by(3) {
        let now = y / 20..(y + 100usize).div_ceil(20);
        if shown.0 != now {
            let all = now.clone().flat_map(|i| at(0.0, 20.0 * i as f64, &rows[i])).collect();
            shown = (now, list(all));
        }
        let cmds = [vec![clip(0.0, 0.0, 200.0, 100.0, 12.0)], at(0.0, -(y as f64), &shown.1), vec![Cmd::PopClip]];
        let f = frame(cmds.concat());
        let cost = counts.measure(&f, 1.0).unwrap();
        costs.push((cost.kept, cost.drawn));
        same(&shows, &f, &format!("{y}"));
    }
    let most = costs[20..].iter().filter(|(kept, drawn)| kept * 2 > *drawn).count();
    assert!(most > 70, "{costs:?}");
}

/// The same lists anew, of which nothing is kept.
fn anew(l: &Rc<DisplayList>) -> Rc<DisplayList> {
    let mut l = DisplayList::clone(l);
    for c in &mut l.cmds {
        if let Cmd::List(l) | Cmd::Group(l) | Cmd::Child { list: l, .. } = c {
            *l = anew(l);
        }
    }
    Rc::new(l)
}

/// What paints beside the item it is of, an item of 40 by 20 at the origin.
fn overhangs() -> Vec<(&'static str, Vec<Cmd>)> {
    let shadow = |offset: Point, blur: f64, spread: f64| {
        let rect = Rect::new(0.0, 0.0, 40.0, 20.0);
        Cmd::from(ShadowCmd { rect, radii: [4.0; 4], color: Color::WHITE, offset, blur, spread })
    };
    let path = Path(vec![PathEl::Move(Point::new(0.0, 10.0)), PathEl::Line(Point::new(40.0, 10.0))]);
    let pen =
        Stroke { width: 30.0, cap: Cap::Flat, join: Join::Miter, miter_limit: 2.0, dash: Vec::new(), dash_offset: 0.0 };
    let stroke =
        PathCmd { path: Rc::new(path), fill: None, stroke: Some((Paint::Solid(Color::WHITE), pen)), antialias: true };
    let off = Offscreen::default();
    let text = off.text();
    let words = |style, origin: Point| {
        let font = FontSpec { pixel_size: 12.0, ..Default::default() };
        let layout = text.layout(&TextRequest::new("Aj", font));
        Cmd::from(TextCmd { layout, origin, color: Color::WHITE, style, render: TextRender::Native, selection: None })
    };
    let child =
        |x: f64, y: f64, cmds| Cmd::Child { transform: Affine::translate(x, y), opacity: 1.0, list: list(cmds) };
    let small = || Cmd::from(rounded(0.0, 0.0, 12.0, 12.0, 0xff40c0ff, 5.0));
    let blur =
        EffectShadow { color: Color::WHITE, opacity: 1.0, blur: 12.0, offset: Point::new(0.0, 25.0), scale: 1.2 };
    let source = TextureDef {
        id: TextureId(990),
        list: list(vec![small()]),
        source_rect: Rect::new(0.0, 0.0, 40.0, 20.0),
        size: None,
        mipmap: false,
        samples: 1,
        revision: 1,
    };
    let effect = EffectCmd {
        shadow: Some(blur),
        ..EffectCmd::new(TextureSource::Texture(TextureId(990)), Rect::new(0.0, 0.0, 40.0, 20.0))
    };
    vec![
        ("a shadow", vec![shadow(Point::new(0.0, 30.0), 10.0, 4.0)]),
        ("a shadow above", vec![shadow(Point::new(-30.0, -30.0), 16.0, 0.0)]),
        ("a stroke", vec![Cmd::from(stroke)]),
        ("a text", vec![words(TextStyleEffect::Normal, Point::new(0.0, 14.0))]),
        ("a raised text", vec![words(TextStyleEffect::Raised(hex(0xffff0000)), Point::new(35.0, 0.0))]),
        ("a child beside its parent", vec![child(0.0, 60.0, vec![child(-50.0, 0.0, vec![small()])])]),
        (
            "a turned child",
            vec![
                save(turn(60.0, 0.0, 0.0), 1.0),
                Cmd::List(list(vec![Cmd::from(rect(0.0, 0.0, 60.0, 6.0, 0xffffff00))])),
                Cmd::Restore,
            ],
        ),
        ("a scaled child", vec![save(Affine::scale(3.0, 5.0), 1.0), child(2.0, 2.0, vec![small()]), Cmd::Restore]),
        ("a group", vec![save(Affine::translate(0.0, 30.0), 0.5), Cmd::Group(list(vec![small()])), Cmd::Restore]),
        ("a clip", vec![clip(0.0, 0.0, 40.0, 33.4, 0.0), child(0.0, 25.3, vec![small()]), Cmd::PopClip]),
        (
            "an edge beside a clip",
            vec![
                clip(0.0, 10.4, 40.0, 9.0, 0.0),
                Cmd::from(rounded(0.0, 0.0, 30.0, 10.3, 0xffffffff, 1.0)),
                Cmd::PopClip,
            ],
        ),
        ("an effect", vec![Cmd::from(source), Cmd::from(effect)]),
        ("nothing", vec![child(0.0, 0.0, vec![])]),
    ]
}

/// A page that moves by `by`, in a view of 100 by 60 at 50,20.
fn viewed(page: &Rc<DisplayList>, by: (f64, f64)) -> Frame {
    frame(vec![
        clip(50.0, 20.0, 100.0, 60.0, 0.0),
        Cmd::Child { transform: Affine::translate(by.0, by.1), opacity: 1.0, list: page.clone() },
        Cmd::PopClip,
    ])
}

/// Whatever is out of sight shows up as soon as any of it is in sight, though its item isn't.
#[test]
fn lists_out_of_sight_come_into_sight() {
    let _one = lock();
    let fresh = Offscreen::default();
    for (what, cmds) in overhangs() {
        let off = Offscreen::default();
        let item = list(cmds);
        let filler = list(vec![Cmd::from(rect(0.0, 0.0, 20.0, 20.0, 0xff303040))]);
        // The page anew in each paint, as with something in it that changes, and the same page.
        let page = || {
            let at = |x, y, l: &Rc<DisplayList>| Cmd::Child {
                transform: Affine::translate(x, y),
                opacity: 1.0,
                list: l.clone(),
            };
            list(vec![at(60.0, 40.0, &filler), at(70.0, 30.0, &item)])
        };
        let kept = page();
        for (dir, name) in [((0.0, 1.0), "down"), ((0.0, -1.0), "up"), ((1.0, 0.0), "right"), ((-1.0, 0.0), "left")] {
            for step in [150.0, 149.0, 71.3, 60.7, 50.0, 41.5, 30.0, 13.0, 0.0, 150.0] {
                let by = (dir.0 * step, dir.1 * step);
                let want = fresh.render(&viewed(&anew(&kept), by), 1.0).unwrap();
                for (page, kind) in [(page(), "new"), (kept.clone(), "same")] {
                    let shown = off.render(&viewed(&page, by), 1.0).unwrap();
                    // What was moved to where it is can round an edge between two pixels the other way.
                    let off = shown.rgba.iter().zip(want.rgba.iter()).map(|(a, b)| a.abs_diff(*b)).max();
                    assert!(off <= Some(1), "{what}, {name} by {step}, on the {kind} page: {off:?}");
                }
            }
        }
    }
}

/// An item out of sight that grows, or comes to paint beside itself.
#[test]
fn lists_out_of_sight_change() {
    let _one = lock();
    let off = Offscreen::default();
    let child = |y: f64, l: &Rc<DisplayList>| Cmd::Child {
        transform: Affine::translate(70.0, y),
        opacity: 1.0,
        list: l.clone(),
    };
    let plain = list(vec![Cmd::from(rect(0.0, 0.0, 40.0, 20.0, 0xffffffff))]);
    let row = list(vec![Cmd::from(rect(0.0, 0.0, 40.0, 20.0, 0xff4060ff))]);
    let draw = |last: &Rc<DisplayList>, what: &str| {
        for i in 0..3 {
            let page = list(vec![child(30.0, &row), child(-15.0, last), child(105.0, last)]);
            same(&off, &viewed(&page, (0.0, 0.0)), &format!("{what}, {i}"));
        }
    };
    draw(&plain, "plain");
    draw(&list(vec![Cmd::from(rect(0.0, -40.0, 40.0, 80.0, 0xffffffff))]), "grown");
    draw(&plain, "plain again");
    for (what, cmds) in overhangs() {
        draw(&list(cmds), what);
        draw(&plain, "plain again");
    }
    // One that is turned up, or let out of a clip that let nothing through.
    let shut = |opacity: f32, w: f64| {
        let page = list(vec![
            clip(0.0, 0.0, w, 200.0, 0.0),
            save(Affine::IDENTITY, opacity),
            child(30.0, &plain),
            Cmd::Restore,
            Cmd::PopClip,
        ]);
        viewed(&page, (0.0, 0.0))
    };
    for (opacity, w) in [(0.0, 200.0), (0.0, 200.0), (1.0, 200.0), (1.0, 0.0), (1.0, 0.0), (1.0, 200.0), (0.5, 200.0)] {
        same(&off, &shut(opacity, w), &format!("opacity {opacity}, {w} wide"));
    }
}

/// A texture is drawn out of sight too: another item can show it.
#[test]
fn textures_of_lists_out_of_sight_are_drawn() {
    let _one = lock();
    let off = Offscreen::default();
    let def = |color: u32, revision: u64| TextureDef {
        id: TextureId(991),
        list: list(vec![Cmd::from(rect(0.0, 0.0, 20.0, 20.0, color))]),
        source_rect: Rect::new(0.0, 0.0, 20.0, 20.0),
        size: None,
        mipmap: false,
        samples: 1,
        revision,
    };
    let image = ImageCmd {
        source: TextureSource::Texture(TextureId(991)),
        src: Rect::default(),
        dst: Rect::new(80.0, 40.0, 20.0, 20.0),
        radii: [0.0; 4],
        sampling: Sampling::default(),
        tint: Color::WHITE,
    };
    for (i, color) in [0xffff0000, 0xffff0000, 0xff00ff00, 0xff0000ff].into_iter().enumerate() {
        let away = list(vec![Cmd::from(rect(0.0, 0.0, 9.0, 9.0, color)), Cmd::from(def(color, color.into()))]);
        let page = list(vec![
            Cmd::Child { transform: Affine::translate(0.0, 500.0), opacity: 1.0, list: away },
            Cmd::from(image.clone()),
        ]);
        same(&off, &viewed(&page, (0.0, 0.0)), &format!("texture {i}"));
        Shot(off.render(&viewed(&page, (0.0, 0.0)), 1.0).unwrap()).is(90, 50, color & 0xffffff, 0);
    }
}
