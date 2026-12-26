//! Text through the renderer. Fonts as for the unit tests of `text`.

mod common;

use std::path::PathBuf;
use std::rc::Rc;

use common::{lock, save};
use dux_rune::Offscreen;
use dux_scene::*;

const SIZE: u32 = 80;

/// Black text on white, with `text` at 20, 20.
fn shoot(text: &str, turn: Affine) -> Pixels {
    shoot_with(text, |cmd| vec![save(turn, 1.0), cmd, Cmd::Restore])
}

fn shoot_with(text: &str, cmds: impl FnOnce(Cmd) -> Vec<Cmd>) -> Pixels {
    let _one = lock();
    let dir = std::env::var_os("DUX_TEST_FONTS").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join("dux-rune/ref/dux-qml-common/DCommon/assets/fonts")
    });
    let flex = dir.join("google-sans-flex/GoogleSansFlex.ttf");
    assert!(flex.is_file(), "no {}: set DUX_TEST_FONTS to dux-qml-common's DCommon/assets/fonts", flex.display());
    let o = Offscreen::default();
    o.text().add_font_file(&flex).unwrap();
    let font = FontSpec { families: vec!["Google Sans Flex".into()], pixel_size: 20.0, ..Default::default() };
    let cmd = TextCmd {
        layout: o.text().layout(&TextRequest::new(text, font)),
        origin: Point::new(20.0, 20.0),
        color: Color::BLACK,
        style: TextStyleEffect::Normal,
        render: TextRender::Qt,
        selection: None,
    };
    let cmds = cmds(Cmd::from(cmd));
    let side = f64::from(SIZE);
    let frame = Frame { list: Rc::new(DisplayList { cmds }), size: Size::new(side, side), clear: Color::WHITE };
    // Again: the second frame draws from the atlases as the first left them, the third what the second kept.
    let first = o.render(&frame, 1.0).unwrap();
    for _ in 0..2 {
        assert!(first.rgba == o.render(&frame, 1.0).unwrap().rgba, "the frames differ");
    }
    first
}

/// The box of the pixels `keep` takes: left, top, right, bottom.
fn box_of(p: &Pixels, keep: impl Fn([u8; 4]) -> bool) -> Option<[u32; 4]> {
    let mut b: Option<[u32; 4]> = None;
    for (i, _) in p.rgba.as_chunks::<4>().0.iter().enumerate().filter(|(_, px)| keep(**px)) {
        let (x, y) = (i as u32 % p.width, i as u32 / p.width);
        b = Some(b.map_or([x, y, x + 1, y + 1], |b| [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)]));
    }
    b
}

/// By green, which is where the pixel is when the channels lie beside each other.
fn dark(p: [u8; 4]) -> bool {
    p[1] < 128
}

#[test]
fn text_lands_where_qt_draws_it() {
    // Read off a grab of Qt's window.
    let want = if cfg!(target_os = "macos") { [21, 25, 37, 39] } else { [22, 25, 37, 39] };
    assert_eq!(box_of(&shoot("HI", Affine::IDENTITY), dark), Some(want));
}

#[test]
fn turned_text_is_drawn_as_paths() {
    let quarter = Affine([0.0, 1.0, -1.0, 0.0, f64::from(SIZE), 0.0]);
    let [x0, y0, x1, y1] = box_of(&shoot("HI", quarter), dark).unwrap();
    // The box above turned about the middle, give or take the coverage of an edge.
    let want = [SIZE - 39, 22, SIZE - 25, 37];
    assert!([x0, y0, x1, y1].iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1), "{x0} {y0} {x1} {y1}, not {want:?}");
}

#[test]
#[ignore = "needs an installed colour emoji font"]
fn emoji_have_colours() {
    let yellow = |p: [u8; 4]| p[0] > 200 && p[1] > 150 && p[2] < 100;
    let [x0, y0, x1, y1] = box_of(&shoot("😀", Affine::IDENTITY), yellow).expect("a yellow face");
    assert!(x0 >= 18 && x1 <= 50 && x1 - x0 > 12 && y1 - y0 > 12 && y0 >= 18 && y1 <= 50, "{x0} {y0} {x1} {y1}");
}

/// Qt colours the edges of text there, whatever it is drawn onto and through.
#[test]
#[cfg(target_os = "macos")]
fn edges_are_coloured_on_macos() {
    let colour = |p: &Pixels| {
        let spread = |c: &[u8; 4]| c[..3].iter().max().unwrap() - c[..3].iter().min().unwrap();
        p.rgba.as_chunks::<4>().0.iter().map(spread).max().unwrap()
    };
    let round = |w| Clip { rect: Rect::new(10.0, 10.0, w, 50.0), radii: [8.0; 4] };
    let plain = shoot("HI", Affine::IDENTITY);
    assert!((140..175).contains(&colour(&plain)), "157 in Qt, not {}", colour(&plain));
    let faded = shoot_with("HI", |t| vec![save(Affine::IDENTITY, 0.5), t, Cmd::Restore]);
    assert!((70..88).contains(&colour(&faded)), "78 in Qt, not {}", colour(&faded));
    let clipped = shoot_with("HI", |t| vec![Cmd::PushClip(round(60.0)), t, Cmd::PopClip]);
    assert!(clipped.rgba == plain.rgba, "a clip around it all");
    let cut = shoot_with("HI", |t| vec![Cmd::PushClip(round(20.0)), t, Cmd::PopClip]);
    assert_eq!(box_of(&cut, dark), Some([21, 25, 30, 39]), "a clip through the H");
}
