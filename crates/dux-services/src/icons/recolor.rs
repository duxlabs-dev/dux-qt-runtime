//! The colour of symbolic icons in the way of KDE: a style sheet in the SVG with a rule for each role.
//!
//! Ported from src/core/iconimageprovider.cpp of dux-qt-runtime (LGPL-3.0-only).

/// Gives the `.ColorScheme-Text` rule of an SVG another colour, as `rrggbb`. Nothing if it has no such rule.
///
/// Works on bytes, whatever the encoding of the file.
pub fn recolor_svg(svg: &[u8], color: &str) -> Option<Vec<u8>> {
    let (start, end) = style_sheet(svg)?;
    let css = &svg[start..end];

    let mut out = svg[..start].to_vec();
    let mut done = 0;
    let mut at = 0;
    while at < css.len() {
        let Some((from, to)) = rule_start(css, at).and_then(|body| text_color(css, body)) else {
            at += 1;
            continue;
        };
        out.extend(&css[done..from]);
        out.push(b'#');
        out.extend(color.as_bytes());
        done = to;
        at = to;
    }
    if done == 0 {
        return None;
    }
    out.extend(&svg[start + done..]);
    Some(out)
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

fn find(text: &[u8], pattern: &[u8], from: usize) -> Option<usize> {
    text.get(from..)?.windows(pattern.len()).position(|w| w == pattern).map(|i| from + i)
}

fn skip_space(text: &[u8], from: usize) -> usize {
    from + text[from..].iter().take_while(|b| is_space(**b)).count()
}

/// The inside of the first `<style id="current-color-scheme">`.
fn style_sheet(svg: &[u8]) -> Option<(usize, usize)> {
    let mut from = 0;
    loop {
        let tag = find(svg, b"<style", from)? + 6;
        from = tag;
        let close = find(svg, b">", tag)?;
        let attributes = &svg[tag..close];
        if !attributes.first().is_some_and(|b| is_space(*b))
            || attributes.ends_with(b"/")
            || !(0..attributes.len()).any(|i| is_scheme_id(attributes, i))
        {
            continue;
        }
        return Some((close + 1, find(svg, b"</style", close + 1)?));
    }
}

/// Whether ` id="current-color-scheme"` is at a position.
fn is_scheme_id(attributes: &[u8], at: usize) -> bool {
    let inner = || {
        let (_, rest) = attributes[at..].split_first().filter(|(first, _)| is_space(**first))?;
        let rest = rest.strip_prefix(b"id")?;
        let rest = rest[skip_space(rest, 0)..].strip_prefix(b"=")?;
        let rest = &rest[skip_space(rest, 0)..];
        let quote = *rest.first().filter(|q| matches!(q, b'"' | b'\''))?;
        Some(rest[1..].strip_prefix(b"current-color-scheme")?.first() == Some(&quote))
    };
    inner().unwrap_or(false)
}

/// The start of the body of a text rule that follows another rule, or the start of the sheet, at a position. The class
/// is its whole selector: only comments may stand before it.
fn rule_start(css: &[u8], at: usize) -> Option<usize> {
    let after = |start: usize| {
        let mut i = start;
        loop {
            i = skip_space(css, i);
            if !css[i..].starts_with(b"/*") {
                break;
            }
            i = find(css, b"*/", i + 2)? + 2;
        }
        let rest = css[i..].strip_prefix(b".ColorScheme-Text")?;
        let rest = rest[skip_space(rest, 0)..].strip_prefix(b"{")?;
        Some(css.len() - rest.len())
    };
    let start = (at == 0).then(|| after(0)).flatten();
    start.or_else(|| {
        let length = [&b"}"[..], b"<![CDATA["].iter().find(|p| css[at..].starts_with(p))?.len();
        after(at + length)
    })
}

/// The value of the last `color` in the body of a rule.
fn text_color(css: &[u8], body: usize) -> Option<(usize, usize)> {
    let until =
        |from: usize, ends: &[u8]| css[from..].iter().position(|b| ends.contains(b)).map_or(css.len(), |i| from + i);
    let end = until(body, b"{}");
    (body..end).rev().find_map(|at| {
        let starts = at == body || is_space(css[at - 1]) || css[at - 1] == b';';
        let name = at + b"color".len();
        if !starts || !css[at..].starts_with(b"color") {
            return None;
        }
        let colon = skip_space(css, name);
        (css.get(colon) == Some(&b':')).then(|| (colon + 1, until(colon + 1, b";{}")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recolors_only_text_rules() {
        let sheet = |css: &str| format!(r#"<svg><style type="text/css" id="current-color-scheme">{css}</style></svg>"#);
        // "@" stands for the new colour.
        let cases = [
            (
                ".ColorScheme-Text { color:#444444; } .X { color:#1; }",
                ".ColorScheme-Text { color:@; } .X { color:#1; }",
            ),
            (".X{color:a}.ColorScheme-Text{color:b}", ".X{color:a}.ColorScheme-Text{color:@}"),
            (
                ".ColorScheme-Text{color:a} /* } */ /**/\n.ColorScheme-Text{color:b}",
                ".ColorScheme-Text{color:@} /* } */ /**/\n.ColorScheme-Text{color:@}",
            ),
            (
                ".ColorScheme-Text { stop-color:#1; color: rgb(68, 68, 68) }",
                ".ColorScheme-Text { stop-color:#1; color:@}",
            ),
            ("\n.ColorScheme-Text\n{\n color : #444444;\n}\n", "\n.ColorScheme-Text\n{\n color :@;\n}\n"),
            ("<![CDATA[ .ColorScheme-Text{color:a} ]]>", "<![CDATA[ .ColorScheme-Text{color:@} ]]>"),
        ];
        for (css, expected) in cases {
            let found = recolor_svg(sheet(css).as_bytes(), "e6e9ef");
            let expected = sheet(&expected.replace('@', "#e6e9ef"));
            assert_eq!(String::from_utf8(found.expect(css)).unwrap(), expected);
        }
        let selectors = ".A, .ColorScheme-Text, .B { color:#444444; }";
        let nested = "@media print { .ColorScheme-Text { color:#1; } }";
        for css in [
            selectors,
            nested,
            "",
            ".ColorScheme-Text{}",
            ".ColorScheme-Text{stop-color:a}",
            "/*.ColorScheme-Text{color:a}",
        ] {
            assert_eq!(recolor_svg(sheet(css).as_bytes(), "e6e9ef"), None, "{css}");
        }
    }

    #[test]
    fn finds_the_style_element() {
        let rule = ".ColorScheme-Text{color:a}";
        let recolored = |open: &str| recolor_svg(format!("{open}{rule}</style>").as_bytes(), "abcdef").is_some();
        assert!(recolored("<style\n type='text/css'\n id = 'current-color-scheme'>"));
        assert!(recolored("<style>x</style><style id=\"current-color-scheme\">"));
        for open in [
            "<style>",
            "<style id='current-color-scheme\">",
            "<style xid='current-color-scheme'>",
            "<style id='current-color-scheme'/>",
            "<styles id='current-color-scheme'>",
        ] {
            assert!(!recolored(open), "{open}");
        }
        assert_eq!(recolor_svg(b"<style id='current-color-scheme'>.ColorScheme-Text{color:a}", "abcdef"), None);
    }
}
