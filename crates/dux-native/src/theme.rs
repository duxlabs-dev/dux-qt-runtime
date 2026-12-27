use crate::rune::{Family, TextStyle};
use dux_scene::{Elide, FontSpec, TextEngine, TextRequest, TextWrap};
use std::rc::Rc;

pub struct Theme<T> {
    pub body: TextStyle,
    pub mono: TextStyle,
    pub icon: TextStyle,
    pub dark: bool,
    pub reduced_motion: bool,
    pub tokens: T,
}

impl<T: Default> Default for Theme<T> {
    fn default() -> Self {
        let body = TextStyle::new(13., 400.);
        Self { body, mono: body.mono(), icon: body, dark: false, reduced_motion: false, tokens: T::default() }
    }
}

pub fn text_style(text: &dyn TextEngine, font: &FontSpec) -> TextStyle {
    let mut style = TextStyle::new(font.pixel_size, font.weight.into()).tracking(font.letter_spacing).lh(text
        .metrics(font)
        .line_spacing
        .ceil()
        as f32);
    if !font.families.is_empty() {
        let name = font.families.join(", ");
        style.family = Family::intern(&name);
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        style.optical_size = crate::rune::OpticalSize::FontDefault;
    }
    style.italic = font.italic;
    let mut axes = font.axes.clone();
    if font.stretch != 100 && !axes.iter().any(|(tag, _)| tag == b"wdth") {
        axes.push((*b"wdth", font.stretch.into()));
    }
    let mut features = font.features.clone();
    if !font.kerning && !features.iter().any(|(tag, _)| tag == b"kern") {
        features.push((*b"kern", 0));
    }
    style.intern_variations(&settings(&axes)).intern_features(&settings(&features))
}

pub struct WrappedText {
    /// One line of the layout per line, for `text(...).nowrap()`.
    pub text: String,
    pub truncated: bool,
}

/// Quick's line breaks for `Text.Wrap`, and its ellipsis when `max_lines` cuts the text.
pub fn wrapped_text(
    text: &dyn TextEngine,
    font: &FontSpec,
    value: impl Into<Rc<str>>,
    width: f64,
    max_lines: Option<usize>,
) -> WrappedText {
    let mut request = TextRequest::new(value, font.clone());
    request.width = Some(width.max(0.));
    request.wrap = TextWrap::WordOrAnywhere;
    request.max_lines = max_lines;
    request.elide = Elide::Right;
    let layout = text.layout(&request);
    let mut lines: Vec<String> =
        layout.lines().iter().map(|line| visible(&request.text[line.range.clone()]).into()).collect();
    if let (Some(kept), Some(line), Some(last)) = (layout.kept(), layout.lines().last(), lines.last_mut()) {
        *last = format!("{}\u{2026}", &request.text[line.range.start..kept]);
    }
    WrappedText { text: lines.join("\n"), truncated: layout.truncated() }
}

fn visible(line: &str) -> &str {
    line.trim_end_matches(['\r', '\n', '\u{2028}', '\u{2029}'])
}

fn settings<T: std::fmt::Display>(values: &[([u8; 4], T)]) -> String {
    values
        .iter()
        .filter_map(|(tag, value)| {
            let name = std::str::from_utf8(tag).ok()?;
            Some(format!("'{name}' {value}"))
        })
        .collect::<Vec<_>>()
        .join(", ")
}
