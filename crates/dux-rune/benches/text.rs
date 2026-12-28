//! `cargo bench -p dux-rune --bench text`: the median time of each, in µs. Fonts as for the tests.

use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;

use dux_rune::text::RuneText;
use dux_scene::{
    Affine, Color, FontSpec, Point, TextCmd, TextEngine, TextRender, TextRequest, TextStyleEffect, TextWrap,
};

/// Runs `f` in batches of `n`, each after `before`.
fn time(what: &str, n: usize, mut before: impl FnMut(), mut f: impl FnMut(usize)) {
    let mut took = Vec::new();
    for _ in 0..101 {
        before();
        let start = Instant::now();
        for i in 0..n {
            f(i);
        }
        took.push(start.elapsed().as_secs_f64() * 1e6 / n as f64);
    }
    took.sort_by(f64::total_cmp);
    println!("{what:<52}{:>9.3}  (10 to 90%: {:.3} to {:.3})", took[50], took[10], took[90]);
}

fn main() {
    let dir = std::env::var_os("DUX_TEST_FONTS").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join("dux-rune/ref/dux-qml-common/DCommon/assets/fonts")
    });
    const FONTS: [&str; 2] = [
        "google-sans-flex/GoogleSansFlex.ttf",
        "material-design-icons/variablefont/MaterialSymbolsRounded[FILL,GRAD,opsz,wght].ttf",
    ];
    for font in FONTS.map(|f| dir.join(f)) {
        if !font.is_file() {
            eprintln!("No {}: set DUX_TEST_FONTS to dux-qml-common's DCommon/assets/fonts.", font.display());
            std::process::exit(1);
        }
    }
    let load = || {
        let t = RuneText::new();
        FONTS.iter().for_each(|f| _ = t.add_font_file(&dir.join(f)).expect("a font"));
        t
    };
    let t = load();
    let font = FontSpec { families: vec!["Google Sans Flex".into()], pixel_size: 13.0, ..Default::default() };
    let icon = FontSpec {
        families: vec!["DCommon Material Symbols Rounded".into()],
        pixel_size: 24.0,
        axes: vec![(*b"FILL", 1.0), (*b"wght", 500.0)],
        ..Default::default()
    };
    let label = TextRequest::new("Twenty characters ok", font.clone());
    let paragraph = "The quick brown fox jumps over the lazy dog, and then it goes on for a while. ".repeat(8);
    let mut wrapped = TextRequest::new(paragraph.as_str(), font.clone());
    wrapped.wrap = TextWrap::Word;
    let labels: Vec<_> = (0..1000).map(|i| TextRequest::new(format!("Label number {i:>7}"), font.clone())).collect();
    let icons: Vec<_> = ["settings", "favorite", "search", "home"].map(|n| TextRequest::new(n, icon.clone())).into();

    time("layout, 20 characters, cached", 1000, || (), |_| drop(black_box(t.layout(black_box(&label)))));
    time("layout, icon with axes, cached", 1000, || (), |i| drop(black_box(t.layout(&icons[i % 4]))));
    time(
        "advance, 20 characters, cached",
        1000,
        || (),
        |_| {
            black_box(t.advance(black_box("Twenty characters ok"), &font));
        },
    );
    time(
        "metrics, cached",
        1000,
        || (),
        |_| {
            black_box(t.metrics(black_box(&font)));
        },
    );
    let mut width = 0.0;
    let mut resized = label.clone();
    time(
        "layout, 20 characters, new width",
        200,
        || (),
        |_| {
            width += 0.01;
            resized.width = Some(200.0 + width);
            black_box(t.layout(&resized));
        },
    );
    time(
        "layout, 624 characters wrapped, new width",
        100,
        || (),
        |_| {
            width += 0.01;
            wrapped.width = Some(200.0 + width);
            black_box(t.layout(&wrapped));
        },
    );
    // Texts never seen before, so shaped too.
    let mut n = 0;
    time(
        "layout, 20 characters, new text",
        200,
        || (),
        |_| {
            n += 1;
            black_box(t.layout(&TextRequest::new(format!("Label number {n:>7}"), font.clone())));
        },
    );
    time(
        "layout, 624 characters wrapped, new text",
        10,
        || (),
        |_| {
            n += 1;
            let text = format!("{n:>7}{}", &paragraph[7..]);
            black_box(t.layout(&TextRequest { text: text.into(), ..wrapped.clone() }));
        },
    );

    let mut fresh = Vec::new();
    time(
        "the same and its ink",
        200,
        || (),
        |_| {
            n += 1;
            fresh.push(t.layout(&TextRequest::new(format!("Label number {n:>7}"), font.clone())));
            black_box(fresh[fresh.len() - 1].ink());
        },
    );
    let cmds: Vec<_> = labels
        .iter()
        .enumerate()
        .map(|(i, r)| TextCmd {
            layout: t.layout(r),
            origin: Point::new(0.0, i as f64 * 16.0),
            color: Color { r: 0.1, g: 0.1, b: 0.1, a: 1.0 },
            style: TextStyleEffect::Normal,
            render: TextRender::Qt,
            selection: None,
        })
        .collect();
    let mut out = Vec::new();
    let clip = [0.0, 0.0, 1e6, 1e6];
    for (what, k) in [("emit, 20 characters, in the atlas", 2.0), ("emit, 20 characters, in the atlas, scale 1", 1.0)] {
        time(
            what,
            1000,
            || t.begin_frame(0),
            |i| {
                if i == 0 {
                    out.clear();
                }
                assert!(t.emit(&cmds[i], Affine([k, 0.0, 0.0, k, 0.0, 0.0]), clip, 1.0, &mut out));
            },
        );
    }
}
