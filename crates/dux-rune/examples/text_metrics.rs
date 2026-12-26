//! Prints how dux-qml-common's fonts measure, as JSON with an object a line:
//!
//!     cargo run -p dux-rune --example text_metrics -- .../DCommon/assets/fonts > rune.json
//!
//! `text_metrics.qml` prints the same from Qt, for `diff` to compare.

use std::path::{Path, PathBuf};

use dux_rune::text::RuneText;
use dux_scene::{Elide, FontSpec, TextEngine, TextRequest, TextWrap};

const FONTS: [(&str, &str); 5] = [
    ("google-sans-flex/GoogleSansFlex.ttf", "Google Sans Flex"),
    (
        "material-design-icons/variablefont/MaterialSymbolsRounded[FILL,GRAD,opsz,wght].ttf",
        "DCommon Material Symbols Rounded",
    ),
    ("nerd-fonts/FiraCodeNerdFont-Regular.ttf", "FiraCode Nerd Font"),
    ("notable/Notable-Regular.ttf", "Notable"),
    ("dm-serif-display/DMSerifDisplay-Regular.ttf", "DM Serif Display"),
];
const SIZES: [f32; 8] = [10.0, 11.0, 12.0, 13.0, 14.0, 16.0, 20.0, 24.0];
const WEIGHTS: [u16; 3] = [400, 500, 700];
const TEXTS: [&str; 8] = [
    "Hello, World! AVA fi",
    "The quick brown fox jumps over the lazy dog",
    "0123456789",
    "settings",
    "Wrapped text, which breaks at words",
    " ",
    "",
    "a\tb",
];

fn number(v: f64) -> String {
    // Without a negative zero.
    format!("{:.3}", if v.abs() < 5e-4 { 0.0 } else { v })
}

fn fields(values: &[(&str, f64)]) -> String {
    values.iter().map(|(k, v)| format!(",\"{k}\":\"{}\"", number(*v))).collect()
}

fn main() {
    let Some(dir) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: text_metrics <dux-qml-common>/DCommon/assets/fonts");
        std::process::exit(2);
    };
    let t = RuneText::new();
    for (file, _) in FONTS {
        if let Err(e) = t.add_font_file(&dir.join(Path::new(file))) {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
    let mut lines = Vec::new();
    for (_, family) in FONTS {
        for size in SIZES {
            for weight in WEIGHTS {
                measure(&t, family, size, weight, &mut lines);
            }
        }
    }
    println!("[\n{}\n]", lines.join(",\n"));
}

fn measure(t: &RuneText, family: &str, size: f32, weight: u16, lines: &mut Vec<String>) {
    let font = FontSpec { families: vec![family.into()], pixel_size: size, weight, ..Default::default() };
    let head = format!("{{\"family\":\"{family}\",\"size\":{size},\"weight\":{weight}");
    let m = t.metrics(&font);
    let metrics = fields(&[
        ("ascent", m.ascent),
        ("descent", m.descent),
        ("leading", m.leading),
        ("height", m.height),
        ("lineSpacing", m.line_spacing),
        ("xHeight", m.x_height),
        ("averageCharacterWidth", m.average_char_width),
        ("maximumCharacterWidth", m.max_char_width),
        ("minimumLeftBearing", m.min_left_bearing),
        ("minimumRightBearing", m.min_right_bearing),
        ("underlinePosition", m.underline_position),
        ("overlinePosition", m.overline_position),
        ("strikeOutPosition", m.strikeout_position),
        ("lineWidth", m.line_width),
    ]);
    lines.push(format!("{head}{metrics}}}"));
    for text in TEXTS {
        let mut r = TextRequest::new(text, font.clone());
        let whole = t.layout(&r);
        (r.width, r.wrap) = (Some(100.0), TextWrap::Word);
        let wrapped = t.layout(&r);
        (r.wrap, r.elide) = (TextWrap::None, Elide::Right);
        let elided = t.layout(&r);
        let sizes = fields(&[
            ("advance", t.advance(text, &font)),
            ("implicitWidth", whole.natural_width()),
            ("implicitHeight", whole.size().h),
            ("baseline", whole.lines()[0].baseline),
            ("wrappedWidth", wrapped.size().w),
            ("wrappedHeight", wrapped.size().h),
            ("elidedWidth", elided.size().w),
        ]);
        lines.push(format!("{head},\"text\":\"{}\"{sizes}}}", text.replace('\t', "\\t")));
    }
}
