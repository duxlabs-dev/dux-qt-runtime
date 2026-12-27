//! Colour strings.

use dux_scene::Color;

/// `#rgb`, `#rrggbb`, `#aarrggbb`, `#rrrgggbbb`, `#rrrrggggbbbb`, an SVG name or `transparent`.
pub fn parse(s: &str) -> Option<Color> {
    let Some(hex) = s.strip_prefix('#') else {
        let name: String = s.chars().filter(|c| !matches!(c, ' ' | '\t')).map(|c| c.to_ascii_lowercase()).collect();
        if name == "transparent" {
            return Some(Color::TRANSPARENT);
        }
        let i = NAMES.binary_search_by(|(n, _)| (*n).cmp(&name)).ok()?;
        let v = NAMES[i].1;
        return Some(Color::from_rgb(v));
    };
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let part = |at: usize, len: usize| {
        let n = u32::from_str_radix(&hex[at..at + len], 16).ok()?;
        Some(channel(n as f32 / ((1u32 << (4 * len)) - 1) as f32))
    };
    let (alpha, n) = match hex.len() {
        3 => (false, 1),
        6 => (false, 2),
        8 => (true, 2),
        9 => (false, 3),
        12 => (false, 4),
        _ => return None,
    };
    let a = if alpha { part(0, n)? } else { 1.0 };
    let at = if alpha { n } else { 0 };
    Some(Color::rgba(part(at, n)?, part(at + n, n)?, part(at + 2 * n, n)?, a))
}

/// `#rrggbb`, or `#aarrggbb` for a colour that isn't opaque.
pub fn name(c: Color) -> String {
    let [r, g, b, a] = [c.r, c.g, c.b, c.a].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    if a == 255 { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{a:02x}{r:02x}{g:02x}{b:02x}") }
}

/// Hue is negative for greys, as in Qt.
pub fn to_hsv(c: Color) -> (f32, f32, f32) {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    (hue(c, max, max - min), if max > 0.0 { channel((max - min) / max) } else { 0.0 }, max)
}

pub fn to_hsl(c: Color) -> (f32, f32, f32) {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let (d, l) = (max - min, f32::midpoint(max, min));
    let s = if d == 0.0 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
    (hue(c, max, d), channel(s), ((max * 65535.).round() + (min * 65535.).round()).mul_add(0.5, 0.5).floor() / 65535.)
}

fn hue(c: Color, max: f32, d: f32) -> f32 {
    if d == 0.0 {
        return -1.0;
    }
    let h = if max == c.r {
        (c.g - c.b) / d
    } else if max == c.g {
        (c.b - c.r) / d + 2.0
    } else {
        (c.r - c.g) / d + 4.0
    };
    steps((h / 6.0).rem_euclid(1.0))
}

/// Hues are kept in hundredths of a degree.
fn steps(hue: f32) -> f32 {
    (hue * 36000.).round() / 36000.
}

pub fn from_hsv(h: f32, s: f32, v: f32, a: f32) -> Color {
    let h = steps(h);
    // As greys have it.
    let s = if h < 0.0 { 0.0 } else { s };
    let f = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    clamped(f(5.0), f(3.0), f(1.0), a)
}

pub fn from_hsl(h: f32, s: f32, l: f32, a: f32) -> Color {
    let s = if h < 0.0 { 0.0 } else { s };
    let v = l + s * l.min(1.0 - l);
    let c = from_hsv(h, if v > 0.0 { 2.0 * (1.0 - l / v) } else { 0.0 }, v, a);
    // Half is a step above the half of all steps, which leaves the least one in a full colour.
    let none = |n: f32| if n < 1.5 / 65535. { 0.0 } else { n };
    Color::rgba(none(c.r), none(c.g), none(c.b), c.a)
}

/// One channel as it is kept. NaN is 0.
pub fn channel(v: f32) -> f32 {
    let v = if v.is_nan() { 0. } else { v.clamp(0., 1.) };
    (v * 65535.).round() / 65535.
}
/// A colour from channels that may be out of range.
pub fn clamped(r: f32, g: f32, b: f32, a: f32) -> Color {
    let c = channel;
    Color::rgba(c(r), c(g), c(b), c(a))
}

pub fn lighter(c: Color, factor: f32) -> Color {
    if factor <= 0.0 {
        return c;
    }
    let (h, mut s, v) = to_hsv(c);
    let mut v = (v * 65535. * (factor * 100.).round() / 100.).floor() / 65535.;
    if v > 1.0 {
        s = (s - (v - 1.0)).max(0.0);
        v = 1.0;
    }
    from_hsv(h, s, v, c.a)
}

pub fn darker(c: Color, factor: f32) -> Color {
    if factor <= 0.0 {
        return c;
    }
    let (h, s, v) = to_hsv(c);
    from_hsv(h, s, (v * 65535. * 100. / (factor * 100.).round()).floor() / 65535., c.a)
}

/// `Qt.tint`.
pub fn tint(base: Color, tint: Color) -> Color {
    if tint.a >= 1.0 {
        return tint;
    }
    if tint.a <= 0.0 {
        return base;
    }
    let (a, inv) = (tint.a, 1.0 - tint.a);
    clamped(tint.r * a + base.r * inv, tint.g * a + base.g * inv, tint.b * a + base.b * inv, a + inv * base.a)
}

static NAMES: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("cyan", 0x00ffff),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("grey", 0x808080),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_names() {
        for (s, n) in
            [("#f00", "#ff0000"), ("#80ff0000", "#80ff0000"), ("SteelBlue", "#4682b4"), ("transparent", "#00000000")]
        {
            assert_eq!(name(parse(s).unwrap()), n);
        }
        for s in ["", "#", "#12", "#gggggg", "nocolour", "#é12"] {
            assert!(parse(s).is_none(), "{s:?}");
        }
        assert!(NAMES.is_sorted());
    }

    #[test]
    fn converts_hues() {
        let c = parse("#336699").unwrap();
        let (h, s, v) = to_hsv(c);
        assert_eq!(name(from_hsv(h, s, v, 1.0)), "#336699");
        let (h, s, l) = to_hsl(c);
        assert_eq!(name(from_hsl(h, s, l, 1.0)), "#336699");
    }
}
