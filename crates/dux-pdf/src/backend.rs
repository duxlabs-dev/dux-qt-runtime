//! The PDF and its lazy per-page text index can be shared by render jobs.
//! Each job owns its interpreter and rasterizer caches.
use dux_scene::{Buffer, Pixels, Point, Rect, Size};
use hayro::{
    hayro_interpret::{
        self as hi, TransformExt,
        font::{Glyph, GlyphRun},
        hayro_cmap::BfString,
    },
    hayro_syntax::{
        DecryptionError, LoadPdfError, Pdf,
        object::{Array, DateTime, Dict, Name, Object, String as PdfString},
        page::Page,
    },
    kurbo::{BezPath, Rect as Box2},
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::OnceLock,
};

pub struct Book {
    pub pdf: Pdf,
    pub sizes: Vec<Size>,
    pub labels: Vec<String>,
    texts: Vec<OnceLock<Text>>,
    named: OnceLock<HashMap<Vec<u8>, Link>>,
}
#[derive(Clone, Default)]
pub struct Link {
    pub page: i32,
    pub point: Point,
    pub zoom: f64,
    pub url: String,
    pub rect: Rect,
    pub title: String,
    pub level: usize,
    pub before: String,
    pub after: String,
    pub index: usize,
}
pub fn string(bytes: &[u8]) -> String {
    if let Some(raw) = bytes.strip_prefix(&[254, 255]) {
        return String::from_utf16_lossy(
            &raw.as_chunks::<2>().0.iter().copied().map(u16::from_be_bytes).collect::<Vec<_>>(),
        );
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    // Many programs write UTF-8 without its mark.
    str::from_utf8(bytes).map_or_else(|_| bytes.iter().copied().map(document_char).collect(), str::to_owned)
}
/// PDFDocEncoding, which is Latin-1 but for these.
fn document_char(byte: u8) -> char {
    const FROM_80: [char; 33] = [
        '\u{2022}', '\u{2020}', '\u{2021}', '\u{2026}', '\u{2014}', '\u{2013}', '\u{192}', '\u{2044}', '\u{2039}',
        '\u{203a}', '\u{2212}', '\u{2030}', '\u{201e}', '\u{201c}', '\u{201d}', '\u{2018}', '\u{2019}', '\u{201a}',
        '\u{2122}', '\u{fb01}', '\u{fb02}', '\u{141}', '\u{152}', '\u{160}', '\u{178}', '\u{17d}', '\u{131}',
        '\u{142}', '\u{153}', '\u{161}', '\u{17e}', '\u{fffd}', '\u{20ac}',
    ];
    byte.checked_sub(0x80).and_then(|i| FROM_80.get(usize::from(i))).copied().unwrap_or(byte.into())
}
pub fn time(d: &DateTime) -> f64 {
    let days = dux_engine::date::days(d.year.into(), d.month.into(), d.day.into());
    let sign = if d.utc_offset_hour < 0 { -1 } else { 1 };
    let minutes = (days * 24 + i64::from(d.hour) - i64::from(d.utc_offset_hour)) * 60 + i64::from(d.minute)
        - i64::from(d.utc_offset_minute) * sign;
    ((minutes * 60 + i64::from(d.second)) * 1000) as f64
}
impl Book {
    pub fn open(path: &Path, password: &str) -> Result<Self, &'static str> {
        let file = std::fs::read(path).map_err(|_| "file not found")?;
        let pdf = Pdf::new_with_password(file, password).map_err(|e| match e {
            LoadPdfError::Decryption(DecryptionError::PasswordProtected) => "incorrect password",
            LoadPdfError::Decryption(_) => "unsupported security scheme",
            _ => "invalid file format",
        })?;
        let sizes = pdf
            .pages()
            .iter()
            .map(|p| {
                let (w, h) = p.render_dimensions();
                Size::new(w.into(), h.into())
            })
            .collect::<Vec<_>>();
        let texts = (0..sizes.len()).map(|_| OnceLock::new()).collect();
        let labels = labels(&pdf, sizes.len());
        Ok(Self { pdf, sizes, texts, labels, named: OnceLock::new() })
    }
    pub fn raster(&self, page: usize, size: Size) -> Option<Pixels> {
        let p = self.pdf.pages().get(page)?;
        let (w, h) = p.render_dimensions();
        if !(w > 0. && h > 0.) {
            return None;
        }
        let mut x = size.w as f32 / w;
        let mut y = size.h as f32 / h;
        if x <= 0. && y <= 0. {
            x = 1.;
            y = 1.
        } else if x <= 0. {
            x = y
        } else if y <= 0. {
            y = x
        }
        let (width, height) = ((w * x).round().max(1.), (h * y).round().max(1.));
        if !width.is_finite() || !height.is_finite() || width.max(height) > 16384. || width * height > 32_000_000. {
            return None;
        }
        let settings = hayro::PixmapSettings {
            x_scale: (width + 0.001) / w,
            y_scale: (height + 0.001) / h,
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        };
        let pixels = hayro::render(p, &hayro::RenderCache::new(), &Default::default(), &Default::default(), &settings);
        Some(Pixels {
            width: pixels.width().into(),
            height: pixels.height().into(),
            rgba: Buffer::copy_of(pixels.data_as_u8_slice()),
        })
    }
    pub fn text(&self, i: usize) -> Option<&Text> {
        let page = self.pdf.pages().get(i)?;
        Some(self.texts.get(i)?.get_or_init(|| Text::read(page)))
    }
    fn destination(&self, dict: &Dict<'_>) -> Option<Link> {
        let action = dict.get::<Dict>("A");
        if let Some(uri) = action.as_ref().and_then(|a| a.get::<PdfString>("URI")) {
            return Some(Link { page: -1, zoom: 1., url: string(uri.as_bytes()), ..Default::default() });
        }
        let inside = || action.filter(|a| a.get::<Name>("S").is_some_and(|s| s.as_str() == "GoTo"))?.get::<Object>("D");
        match dict.get::<Object>("Dest").or_else(inside)? {
            Object::Array(place) => self.place(&place),
            Object::Name(name) => self.named().get(&*name).cloned(),
            Object::String(name) => self.named().get(name.as_bytes()).cloned(),
            _ => None,
        }
    }
    fn named(&self) -> &HashMap<Vec<u8>, Link> {
        self.named.get_or_init(|| {
            let mut all = HashMap::new();
            let Some(root) = root(&self.pdf) else { return all };
            let mut add = |name: &[u8], value: Option<Object<'_>>| {
                let place = match value {
                    Some(Object::Dict(d)) => d.get::<Array>("D"),
                    Some(Object::Array(place)) => Some(place),
                    _ => None,
                };
                if let Some(link) = place.and_then(|p| self.place(&p)) {
                    all.insert(name.to_vec(), link);
                }
            };
            if let Some(dests) = root.get::<Dict>("Dests") {
                dests.keys().for_each(|name| add(&name, dests.get(&*name)))
            }
            let tree = root.get::<Dict>("Names").and_then(|n| n.get::<Dict>("Dests"));
            for pairs in tree.map_or_else(Vec::new, |t| leaves(t, "Names")) {
                let mut values = pairs.flex_iter();
                while let Some(name) = values.next::<PdfString>() {
                    add(&name, values.next())
                }
            }
            all
        })
    }
    fn place(&self, dest: &Array<'_>) -> Option<Link> {
        let mut values = dest.flex_iter();
        let target = values.next::<Dict>()?.obj_id()?;
        let page = self.pdf.pages().iter().position(|p| p.raw().obj_id() == Some(target))?;
        let kind = values.next::<Name>()?;
        // An f32 would stop at a null, which leaves that coordinate as it is.
        let mut num = || values.next::<Object>().and_then(|v| f32::try_from(v).ok()).map(f64::from);
        let (x, y, zoom) = match kind.as_str() {
            "XYZ" => (num().unwrap_or_default(), num(), num().unwrap_or_default()),
            "FitH" | "FitBH" => (0., num(), 1.),
            _ => return Some(Link { page: page as i32, zoom: 1., ..Default::default() }),
        };
        let pt = self.pdf.pages()[page].initial_transform(true).to_kurbo()
            * hayro::kurbo::Point::new(x, y.unwrap_or_default());
        let top = y.map_or(0., |_| pt.y);
        Some(Link { page: page as i32, point: Point::new(pt.x, top), zoom, ..Default::default() })
    }
    pub fn links(&self, i: usize) -> Vec<Link> {
        let Some(p) = self.pdf.pages().get(i) else { return vec![] };
        let Some(list) = p.raw().get::<Array>("Annots") else { return vec![] };
        list.filter_iter::<Dict>()
            .filter_map(|dict| {
                if dict.get::<Name>("Subtype")?.as_str() != "Link" {
                    return None;
                }
                let mut l = self.destination(&dict)?;
                let mut a = dict.get::<Array>("Rect")?.filter_iter::<f32>().map(f64::from);
                let b = p.initial_transform(true).to_kurbo().transform_rect_bbox(Box2::new(
                    a.next()?,
                    a.next()?,
                    a.next()?,
                    a.next()?,
                ));
                l.rect = rect(b);
                Some(l)
            })
            .collect()
    }
    pub fn bookmarks(&self) -> Vec<Link> {
        let Some(first) = root(&self.pdf).and_then(|r| r.get::<Dict>("Outlines")).and_then(|r| r.get::<Dict>("First"))
        else {
            return vec![];
        };
        let mut pending = vec![(0, first)];
        let mut out = vec![];
        let mut seen = HashSet::new();
        while let Some((depth, d)) = pending.pop() {
            if d.obj_id().is_some_and(|id| !seen.insert(id)) || depth > 128 {
                continue;
            }
            let mut l = self.destination(&d).unwrap_or(Link { page: -1, ..Default::default() });
            l.title = d.get::<PdfString>("Title").map_or_else(String::new, |s| string(s.as_bytes()));
            l.level = depth;
            out.push(l);
            if let Some(next) = d.get::<Dict>("Next") {
                pending.push((depth, next))
            }
            if let Some(child) = d.get::<Dict>("First") {
                pending.push((depth + 1, child))
            }
        }
        out
    }
}
fn root(pdf: &Pdf) -> Option<Dict<'_>> {
    pdf.xref().get(pdf.xref().root_id())
}
/// What the nodes of a name or number tree have at `key`, in order.
fn leaves<'a>(tree: Dict<'a>, key: &str) -> Vec<Array<'a>> {
    let mut pending = vec![tree];
    let mut out = vec![];
    let mut seen = HashSet::new();
    while let Some(node) = pending.pop() {
        if node.obj_id().is_some_and(|id| !seen.insert(id)) {
            continue;
        }
        out.extend(node.get::<Array>(key));
        if let Some(kids) = node.get::<Array>("Kids") {
            let kids: Vec<_> = kids.filter_iter::<Dict>().collect();
            pending.extend(kids.into_iter().rev())
        }
    }
    out
}
/// The pages from one on, up to the next such range.
struct Numbering {
    from: usize,
    style: String,
    prefix: String,
    first: usize,
}
fn labels(pdf: &Pdf, pages: usize) -> Vec<String> {
    let tree = root(pdf).and_then(|r| r.get::<Dict>("PageLabels"));
    let mut ranges = vec![];
    for pairs in tree.map_or_else(Vec::new, |t| leaves(t, "Nums")) {
        let mut values = pairs.flex_iter();
        while let Some(from) = values.next::<usize>() {
            let Some(how) = values.next::<Dict>() else { break };
            ranges.push(Numbering {
                from,
                style: how.get::<Name>("S").map_or_else(String::new, |s| s.as_str().into()),
                prefix: how.get::<PdfString>("P").map_or_else(String::new, |p| string(&p).chars().take(64).collect()),
                first: how.get::<usize>("St").unwrap_or(1).max(1),
            })
        }
    }
    ranges.sort_by_key(|r| r.from);
    let label = |page: usize| match ranges.partition_point(|r| r.from <= page).checked_sub(1) {
        Some(i) => ranges[i].prefix.clone() + &numeral(&ranges[i].style, ranges[i].first + page - ranges[i].from),
        None => (page + 1).to_string(),
    };
    (0..pages).map(label).collect()
}
/// Roman ones and letters get longer with the number, so from some size on it stays decimal.
fn numeral(style: &str, n: usize) -> String {
    const ROMAN: [(usize, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    match style {
        "" => String::new(),
        "R" if n < 4000 => {
            let mut left = n;
            let mut out = String::new();
            for (value, letters) in ROMAN {
                out += &letters.repeat(left / value);
                left %= value
            }
            out
        }
        "A" if n <= 26 * 40 => char::from(b'A' + ((n - 1) % 26) as u8).to_string().repeat((n - 1) / 26 + 1),
        "r" | "a" => numeral(&style.to_uppercase(), n).to_lowercase(),
        _ => n.to_string(),
    }
}
fn rect(r: Box2) -> Rect {
    Rect::new(r.x0, r.y0, r.width(), r.height())
}
#[derive(Default)]
pub struct Text {
    pub text: String,
    pub bounds: Vec<Rect>,
}
impl Text {
    fn read(p: &Page<'_>) -> Self {
        let cache = hi::InterpreterCache::new();
        let (w, h) = p.render_dimensions();
        let mut ctx = hi::Context::new(
            p.initial_transform(true).to_kurbo(),
            Box2::new(0., 0., w.into(), h.into()),
            &cache,
            p.xref(),
            Default::default(),
        );
        let mut result = Self::default();
        hi::interpret_page(p, &mut ctx, &mut result);
        result
    }
    pub fn search(&self, page: usize, query: &str, out: &mut Vec<Link>) {
        if query.is_empty() {
            return;
        }
        let needle = query.to_lowercase();
        let mut haystack = String::new();
        let mut offsets = vec![];
        for (i, c) in self.text.char_indices() {
            haystack.extend(c.to_lowercase());
            offsets.resize(haystack.len(), i)
        }
        for (index, (start, _)) in haystack.match_indices(&needle).enumerate() {
            let (i, last) = (offsets[start], offsets[start + needle.len() - 1]);
            let j = last + self.text[last..].chars().next().map_or(0, char::len_utf8);
            let rect = self.bounds[i..j].iter().copied().reduce(Rect::union).unwrap_or_default();
            let before = self.text[..i]
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .chars()
                .rev()
                .take(64)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let after = self.text[j..].lines().next().unwrap_or_default().chars().take(64).collect();
            out.push(Link {
                page: page as i32,
                index,
                point: Point::new(rect.x, rect.y),
                rect,
                title: self.text[i..j].into(),
                before,
                after,
                ..Default::default()
            })
        }
    }
}
impl<'a> hi::Device<'a> for Text {
    fn draw_path(&mut self, _: &BezPath, _: hi::DrawProps<'a>, _: &hi::DrawMode) {}
    fn push_clip_path(&mut self, _: &hi::ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<hi::SoftMask<'a>>, _: hi::BlendMode, _: bool, _: bool) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
    fn draw_image(&mut self, _: hi::Image<'a, '_>, _: hi::ImageDrawProps<'a>) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: hi::DrawProps<'a>, _: &hi::DrawMode) {
        for g in run.glyphs() {
            let Some(text) = g.as_unicode() else { continue };
            let width = match &**g {
                Glyph::Outline(v) => v.advance_width(),
                Glyph::Type3(v) => v.advance_width(),
            }
            .unwrap_or(500.);
            let t = props.transform * g.transform();
            let b = rect(t.transform_rect_bbox(Box2::new(0., -220., width.into(), 780.)));
            if let Some(last) = self.bounds.last() {
                if (b.y - last.y).abs() > b.h * 0.7 {
                    self.text.push('\n')
                } else if b.x - last.right() > b.h * 0.25 && !self.text.ends_with(' ') {
                    self.text.push(' ')
                }
            }
            match text {
                BfString::Char(c) => self.text.push(c),
                BfString::String(s) => self.text.push_str(&s),
            }
            self.bounds.resize(self.text.len(), b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn open(name: &str, password: &str) -> Result<Book, &'static str> {
        Book::open(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance/pdf/fixtures").join(name),
            password,
        )
    }
    #[test]
    fn protected() {
        assert_eq!(open("protected.pdf", "").err(), Some("incorrect password"));
        let doc = open("protected.pdf", "test").unwrap();
        assert_eq!(doc.text(0).unwrap().text, "Hello PDF");
    }
    #[test]
    fn page_coordinates() {
        let doc = open("sample.pdf", "").unwrap();
        let image = doc.raster(0, Size::default()).unwrap();
        assert_eq!((image.width, image.height), (200, 300));
        let offset = 4 * (280 * 200 + 20);
        assert_eq!(image.rgba[offset..offset + 4], [255, 0, 0, 255]);
        assert_eq!(image.rgba[..4], [255; 4]);
        let link = &doc.links(0)[0];
        assert_eq!(link.rect, Rect::new(10., 84., 70., 20.));
        assert_eq!(doc.bookmarks()[0].point, Point::new(40., 50.));
        let mut results = vec![];
        doc.text(0).unwrap().search(0, "pdf", &mut results);
        assert_eq!(results.len(), 1);
        assert!(link.rect.contains(results[0].point), "{:?}", results[0].rect);
        assert_eq!(results[0].before, "Hello ");
        assert!(doc.raster(0, Size::new(100000., 1.)).is_none());
    }
    #[test]
    fn named_destinations() {
        let doc = open("named.pdf", "").unwrap();
        let to = |l: &Link| (l.page, l.point, l.zoom);
        let links = doc.links(0);
        assert_eq!(
            links.iter().map(to).collect::<Vec<_>>(),
            [(1, Point::new(40., 50.), 2.), (2, Point::default(), 1.), (1, Point::new(0., 50.), 1.)]
        );
        let marks = doc.bookmarks();
        assert_eq!([to(&marks[0]), to(&marks[1])], [(2, Point::default(), 1.), (-1, Point::default(), 0.)]);
    }
    #[test]
    fn page_labels() {
        assert_eq!(open("named.pdf", "").unwrap().labels, ["iii", "iv", "A-1"]);
        assert_eq!(open("sample.pdf", "").unwrap().labels, ["1", "2"]);
        assert_eq!([1, 4, 9, 14, 1990, 3999].map(|n| numeral("R", n)), ["I", "IV", "IX", "XIV", "MCMXC", "MMMCMXCIX"]);
        assert_eq!([1, 26, 27, 80].map(|n| numeral("a", n)), ["a", "z", "aa", "bbbb"]);
        assert_eq!(["r", "A"].map(|s| numeral(s, 1 << 31)), ["2147483648", "2147483648"]);
    }
    #[test]
    fn strings_have_three_encodings() {
        for (bytes, text) in [
            (&b"\xFE\xFF\0R\0\xE9"[..], "R\u{e9}"),
            (b"\xEF\xBB\xBFR\xC3\xA9", "R\u{e9}"),
            (b"R\xC3\xA9", "R\u{e9}"),
            (b"R\xE9sum\xE9 \x84 \xA0", "R\u{e9}sum\u{e9} \u{2014} \u{20ac}"),
        ] {
            assert_eq!(string(bytes), text);
        }
        let doc = open("odd.pdf", "").unwrap();
        assert_eq!(string(doc.pdf.metadata().title.as_deref().unwrap()), "R\u{e9}sum\u{e9}");
    }
    #[test]
    fn a_destination_may_leave_out_coordinates() {
        let marks = open("odd.pdf", "").unwrap().bookmarks();
        let to = |l: &Link| (l.title.clone(), l.point, l.zoom);
        assert_eq!(
            marks.iter().map(to).collect::<Vec<_>>(),
            [("No left".into(), Point::new(0., 50.), 2.), ("No top".into(), Point::new(40., 0.), 0.)]
        );
    }
    #[test]
    fn a_match_in_a_letter_that_grows_has_its_place() {
        let text = "\u{130}stanbul";
        let bounds = (0..text.len()).map(|i| Rect::new(i as f64, 0., 1., 1.)).collect();
        let mut found = vec![];
        Text { text: text.into(), bounds }.search(0, "i", &mut found);
        assert_eq!(
            (&*found[0].title, found[0].rect, &*found[0].after),
            ("\u{130}", Rect::new(0., 0., 2., 1.), "stanbul")
        );
    }
}
