use crate::{Value, valuetype::pixels_per_point};
use dux_scene::FontSpec;
use std::rc::Rc;

/// The scene needs pixel sizes. QML also remembers the unit in which a size was set.
#[derive(Clone)]
pub struct Font {
    pub spec: Rc<FontSpec>,
    pub points: Option<f64>,
    pub style: Rc<str>,
    pub absolute_spacing: bool,
    pub shaping: bool,
    /// Told back only: what stands in for a missing character is looked up by the text around it anyway.
    pub context_merging: bool,
    /// The parts that were set, as bits of [`part`]. What isn't can be inherited.
    pub given: u32,
}
pub mod part {
    pub const FAMILY: u32 = 1;
    pub const STYLE: u32 = 1 << 1;
    pub const SIZE: u32 = 1 << 2;
    pub const WEIGHT: u32 = 1 << 3;
    pub const ITALIC: u32 = 1 << 4;
    pub const UNDERLINE: u32 = 1 << 5;
    pub const OVERLINE: u32 = 1 << 6;
    pub const STRIKEOUT: u32 = 1 << 7;
    pub const STRETCH: u32 = 1 << 8;
    pub const CAPS: u32 = 1 << 9;
    pub const LETTER_SPACING: u32 = 1 << 10;
    pub const WORD_SPACING: u32 = 1 << 11;
    pub const HINTING: u32 = 1 << 12;
    pub const KERNING: u32 = 1 << 13;
    pub const SHAPING: u32 = 1 << 14;
    pub const FEATURES: u32 = 1 << 15;
    pub const AXES: u32 = 1 << 16;
    pub const CONTEXT_MERGING: u32 = 1 << 17;
    pub const TYPOGRAPHIC_LINE: u32 = 1 << 18;
    pub const ALL: u32 = (1 << 19) - 1;
}
/// Fonts that look the same are equal, whoever set their parts.
impl PartialEq for Font {
    fn eq(&self, other: &Self) -> bool {
        self.spec == other.spec
            && self.points == other.points
            && self.style == other.style
            && self.absolute_spacing == other.absolute_spacing
            && self.shaping == other.shaping
            && self.context_merging == other.context_merging
    }
}
impl Font {
    /// Takes these parts of another font.
    pub fn take(&mut self, from: &Self, parts: u32) {
        let (to, spec) = (Rc::make_mut(&mut self.spec), &from.spec);
        let mut each = parts;
        while each != 0 {
            let one = each.isolate_lowest_one();
            each ^= one;
            match one {
                part::FAMILY => to.families.clone_from(&spec.families),
                part::STYLE => self.style = from.style.clone(),
                part::SIZE => (self.points, to.pixel_size) = (from.points, spec.pixel_size),
                part::WEIGHT => to.weight = spec.weight,
                part::ITALIC => to.italic = spec.italic,
                part::UNDERLINE => to.underline = spec.underline,
                part::OVERLINE => to.overline = spec.overline,
                part::STRIKEOUT => to.strikeout = spec.strikeout,
                part::STRETCH => to.stretch = spec.stretch,
                part::CAPS => to.caps = spec.caps,
                part::LETTER_SPACING => {
                    (self.absolute_spacing, to.letter_spacing) = (from.absolute_spacing, spec.letter_spacing)
                }
                part::WORD_SPACING => to.word_spacing = spec.word_spacing,
                part::HINTING => to.hinting = spec.hinting,
                part::KERNING => to.kerning = spec.kerning,
                part::SHAPING => self.shaping = from.shaping,
                part::CONTEXT_MERGING => self.context_merging = from.context_merging,
                part::TYPOGRAPHIC_LINE => to.typographic_line = spec.typographic_line,
                part::FEATURES => to.features.clone_from(&spec.features),
                part::AXES => to.axes.clone_from(&spec.axes),
                _ => {}
            }
        }
    }
}
impl Default for Font {
    fn default() -> Self {
        Self {
            spec: Rc::new(FontSpec { pixel_size: 9. * pixels_per_point(), ..Default::default() }),
            points: Some(9.),
            style: Rc::default(),
            absolute_spacing: false,
            shaping: true,
            context_merging: false,
            given: 0,
        }
    }
}
impl std::ops::Deref for Font {
    type Target = FontSpec;
    fn deref(&self) -> &FontSpec {
        &self.spec
    }
}
impl std::ops::DerefMut for Font {
    fn deref_mut(&mut self) -> &mut FontSpec {
        Rc::make_mut(&mut self.spec)
    }
}
impl From<FontSpec> for Font {
    fn from(spec: FontSpec) -> Self {
        Self { points: None, absolute_spacing: spec.letter_spacing != 0., spec: Rc::new(spec), ..Default::default() }
    }
}
/// Before Qt 6 the heaviest weight was 99. Of two that are as near, the lighter one counts.
fn from_old_weight(weight: u16) -> u16 {
    const OLD: [u16; 9] = [0, 12, 25, 50, 57, 63, 75, 81, 87];
    let nearest = (0..9).min_by_key(|i| OLD[usize::from(*i)].abs_diff(weight)).unwrap_or_default();
    (nearest + 1) * 100
}
pub fn parse(s: &str) -> Option<Value> {
    let parts: Vec<_> = s.split(',').collect();
    if s.is_empty() || (3..10).contains(&parts.len()) {
        return None;
    }
    let mut font = Font { given: part::ALL, ..Default::default() };
    font.families.push(Rc::from(parts[0]));
    let number = |i: usize| parts.get(i)?.parse::<f32>().ok();
    let points = number(1).unwrap_or_default();
    if points > 0. {
        font.points = Some(points.into());
        font.pixel_size = points * pixels_per_point();
    }
    if parts.len() >= 10 {
        if number(2)? > 0. {
            font.points = None;
            font.pixel_size = number(2)?;
        }
        let weight = number(4)? as u16;
        font.weight = if parts.len() < 16 { from_old_weight(weight) } else { weight.clamp(1, 1000) };
        font.italic = number(5)? != 0.;
        font.underline = number(6)? != 0.;
        font.strikeout = number(7)? != 0.;
        font.style = Rc::from(parts.get(16).copied().unwrap_or(""));
        font.absolute_spacing = number(11).unwrap_or_default() != 0.;
        font.letter_spacing = number(12).unwrap_or_default();
        font.word_spacing = number(13).unwrap_or_default();
    }
    Some(Value::Font(Rc::new(font)))
}
pub fn display(f: &Font) -> String {
    let family = f.families.first().map_or("", |s| s.as_ref());
    let (pt, px) = f.points.map_or((-1, f.pixel_size), |p| (p as i32, -1.));
    // How many, then each.
    fn tags<V: std::fmt::Display>(all: &[([u8; 4], V)]) -> String {
        let each = |(tag, v): &([u8; 4], V)| format!(",{}={v}", String::from_utf8_lossy(tag));
        format!("{}{}", all.len(), all.iter().map(each).collect::<String>())
    }
    // The style strategy: what it is without a choice, and a bit for each choice.
    let choices = [(!f.shaping, 1 << 12), (f.context_merging, 1 << 13), (f.typographic_line, 1 << 14)];
    let strategy = choices.iter().filter(|c| c.0).fold(1, |all, c| all | c.1);
    format!(
        "QFont({family},{pt},{px},5,{},{},{},{},0,0,{},{},{},{},0,{strategy},{},{},{})",
        f.weight,
        f.italic as u8,
        f.underline as u8,
        f.strikeout as u8,
        f.caps as u8,
        f.absolute_spacing as u8,
        f.letter_spacing,
        f.word_spacing,
        f.style,
        tags(&f.features),
        tags(&f.axes),
    )
}

/// The curves by number.
pub const EASINGS: &[&str] = &[
    "Linear",
    "InQuad",
    "OutQuad",
    "InOutQuad",
    "OutInQuad",
    "InCubic",
    "OutCubic",
    "InOutCubic",
    "OutInCubic",
    "InQuart",
    "OutQuart",
    "InOutQuart",
    "OutInQuart",
    "InQuint",
    "OutQuint",
    "InOutQuint",
    "OutInQuint",
    "InSine",
    "OutSine",
    "InOutSine",
    "OutInSine",
    "InExpo",
    "OutExpo",
    "InOutExpo",
    "OutInExpo",
    "InCirc",
    "OutCirc",
    "InOutCirc",
    "OutInCirc",
    "InElastic",
    "OutElastic",
    "InOutElastic",
    "OutInElastic",
    "InBack",
    "OutBack",
    "InOutBack",
    "OutInBack",
    "InBounce",
    "OutBounce",
    "InOutBounce",
    "OutInBounce",
    "InCurve",
    "OutCurve",
    "SineCurve",
    "CosineCurve",
    "BezierSpline",
    "TCBSpline",
];

pub fn easing(e: &crate::value::Easing) -> String {
    format!(
        "QEasingCurve({}, {}, {}, {}, )",
        EASINGS.get(e.kind as usize).unwrap_or(&"Custom"),
        e.amplitude,
        e.overshoot,
        e.period
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_description_has_one_two_or_ten_fields_and_more() {
        let taken = |s| super::parse(s).is_some();
        assert!(["Sans", "Sans,10", "Sans,10,-1,5,50,0,0,0,0,0"].into_iter().all(taken));
        assert!(!["", "Sans,10,-1", "Sans,10,5,25,0,0,0,0", "Sans,10,5,25,0,0,0,0,0"].into_iter().any(taken));
    }
}
