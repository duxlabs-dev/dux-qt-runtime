//! `FontLoader`, `FontMetrics` and `TextMetrics`.

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::rc::Rc;

use dux_engine::{
    Engine, Error, Font, Native, Obj, Slot, Value, WeakObj, class, link::resolve_url, part, valuetype::pixels_per_point,
};
use dux_scene::{Affinity, Elide, FontSpec, Rect, TextEngine, TextRequest};

use crate::host;

type R = Result<Value, Error>;

class! {
    pub FONT_LOADER "FontLoader": dux_engine::builtin::QT_OBJECT, mod loader {
        state: |_| Rc::new(Loader);
        props {
            SOURCE "source": Ty::Url;
            NAME "name": Ty::String, flag::READONLY;
            STATUS "status": Ty::Enum("Status"), flag::READONLY;
            FONT "font": Ty::Font, flag::READONLY;
        }
        enums { "Status" { Null = 0, Ready = 1, Loading = 2, Error = 3 } }
    }
}

class! {
    pub FONT_METRICS "FontMetrics": dux_engine::builtin::QT_OBJECT, mod metrics {
        state: |_| Rc::new(Metrics);
        props {
            FONT "font": Ty::Font;
            ASCENT "ascent": Ty::Real, flag::READONLY | flag::COMPUTED;
            DESCENT "descent": Ty::Real, flag::READONLY | flag::COMPUTED;
            HEIGHT "height": Ty::Real, flag::READONLY | flag::COMPUTED;
            LEADING "leading": Ty::Real, flag::READONLY | flag::COMPUTED;
            LINE_SPACING "lineSpacing": Ty::Real, flag::READONLY | flag::COMPUTED;
            MIN_LEFT "minimumLeftBearing": Ty::Real, flag::READONLY | flag::COMPUTED;
            MIN_RIGHT "minimumRightBearing": Ty::Real, flag::READONLY | flag::COMPUTED;
            MAX_WIDTH "maximumCharacterWidth": Ty::Real, flag::READONLY | flag::COMPUTED;
            X_HEIGHT "xHeight": Ty::Real, flag::READONLY | flag::COMPUTED;
            AVERAGE_WIDTH "averageCharacterWidth": Ty::Real, flag::READONLY | flag::COMPUTED;
            UNDERLINE "underlinePosition": Ty::Real, flag::READONLY | flag::COMPUTED;
            OVERLINE "overlinePosition": Ty::Real, flag::READONLY | flag::COMPUTED;
            STRIKE_OUT "strikeOutPosition": Ty::Real, flag::READONLY | flag::COMPUTED;
            LINE_WIDTH "lineWidth": Ty::Real, flag::READONLY | flag::COMPUTED;
            CAPITAL_HEIGHT "capitalHeight": Ty::Real, flag::READONLY | flag::COMPUTED;
        }
        methods {
            "advanceWidth(QString)" => |o, a| with_text(o, a, |t, s, f| t.advance(s, f).into());
            "boundingRect(QString)" => |o, a| with_text(o, a, |t, s, f| bounding(t, s, f).into());
            "tightBoundingRect(QString)" => |o, a| with_text(o, a, |t, s, f| tight(t, s, f).into());
            "elidedText(QString,Qt::TextElideMode,double)(QString,Qt::TextElideMode,double,int)" => |o, a| {
                let mode = elide(a[1].number());
                let width = a[2].number();
                with_text(o, a, |t, s, f| elided(t, s, f, mode, width).into())
            };
        }
    }
}

class! {
    /// The face a font really gets.
    pub FONT_INFO "FontInfo": dux_engine::builtin::QT_OBJECT, mod info {
        state: |_| Rc::new(Info);
        props {
            FONT "font": Ty::Font, flag::FINAL;
            FAMILY "family": Ty::String, flag::READONLY | flag::COMPUTED | flag::FINAL;
            STYLE_NAME "styleName": Ty::String, flag::READONLY | flag::COMPUTED | flag::FINAL;
            PIXEL_SIZE "pixelSize": Ty::Int, flag::READONLY | flag::COMPUTED | flag::FINAL;
            POINT_SIZE "pointSize": Ty::Real, flag::READONLY | flag::COMPUTED | flag::FINAL;
            ITALIC "italic": Ty::Bool, flag::READONLY | flag::COMPUTED | flag::FINAL;
            WEIGHT "weight": Ty::Int, flag::READONLY | flag::COMPUTED | flag::FINAL;
            BOLD "bold": Ty::Bool, flag::READONLY | flag::COMPUTED | flag::FINAL;
            FIXED_PITCH "fixedPitch": Ty::Bool, flag::READONLY | flag::COMPUTED | flag::FINAL;
            STYLE "style": Ty::Enum("Style"), flag::READONLY | flag::COMPUTED | flag::FINAL;
        }
    }
}

class! {
    pub TEXT_METRICS "TextMetrics": dux_engine::builtin::QT_OBJECT, mod text_metrics {
        state: |_| Rc::new(TextMetrics);
        tells: true;
        props {
            FONT "font": Ty::Font, flag::FINAL;
            TEXT "text": Ty::String, flag::FINAL;
            ADVANCE_WIDTH "advanceWidth": Ty::Real, flag::READONLY | flag::COMPUTED | flag::FINAL;
            BOUNDING_RECT "boundingRect": Ty::Rect, flag::READONLY | flag::COMPUTED | flag::FINAL;
            WIDTH "width": Ty::Real, flag::READONLY | flag::COMPUTED | flag::FINAL;
            HEIGHT "height": Ty::Real, flag::READONLY | flag::COMPUTED | flag::FINAL;
            TIGHT_BOUNDING_RECT "tightBoundingRect": Ty::Rect, flag::READONLY | flag::COMPUTED | flag::FINAL;
            ELIDED_TEXT "elidedText": Ty::String, flag::READONLY | flag::COMPUTED | flag::FINAL;
            ELIDE "elide": Ty::Enum(""), flag::FINAL => Def::Num(3.0);
            ELIDE_WIDTH "elideWidth": Ty::Real, flag::FINAL;
            RENDER_TYPE "renderType": Ty::Enum("");
        }
        signals { METRICS "metricsChanged"; }
    }
}

class! {
    /// The names of `font.weight` and its like.
    pub FONT "Font", mod font_names {
        kind: Kind::Abstract("Font is an abstract class");
        props {}
        enums {
            "Weight" {
                Thin = 100, ExtraLight = 200, Light = 300, Normal = 400, Medium = 500, DemiBold = 600, Bold = 700,
                ExtraBold = 800, Black = 900
            }
            "Capitalization" { MixedCase = 0, AllUppercase = 1, AllLowercase = 2, SmallCaps = 3, Capitalize = 4 }
            "HintingPreference" {
                PreferDefaultHinting = 0, PreferNoHinting = 1, PreferVerticalHinting = 2, PreferFullHinting = 3
            }
            "Style" { StyleNormal = 0, StyleItalic = 1, StyleOblique = 2 }
        }
    }
}

pub fn font(o: &Obj, slot: Slot) -> Rc<FontSpec> {
    o.get(slot).as_font().unwrap_or_default()
}

/// The same, kept once for all texts whose font is equal: each made its own when it was created.
pub fn shared(o: &Obj, slot: Slot) -> Rc<FontSpec> {
    thread_local! {
        /// Those met last.
        static MET: RefCell<Vec<Rc<Font>>> = const { RefCell::new(Vec::new()) };
    }
    let Value::Font(font) = o.get(slot) else { return Rc::default() };
    MET.with_borrow_mut(|met| {
        if let Some(at) = met.iter().position(|m| Rc::ptr_eq(m, &font) || *m == font && m.given == font.given) {
            if !Rc::ptr_eq(&met[at], &font) {
                o.set_quiet(slot, Value::Font(met[at].clone()));
            }
            return met[at].spec.clone();
        }
        if met.len() == 8 {
            met.remove(0);
        }
        met.push(font.clone());
        font.spec.clone()
    })
}

/// `Qt.TextElideMode`, and `Text.TextElideMode` by the same numbers.
pub fn elide(n: f64) -> Elide {
    match n as i32 {
        0 => Elide::Left,
        1 => Elide::Right,
        2 => Elide::Middle,
        _ => Elide::None,
    }
}

// What was laid out before a font was added may look different with it.

#[derive(Default)]
struct Users {
    all: RefCell<Vec<WeakObj>>,
    prune_at: Cell<usize>,
}

/// Has `o` measured again when a font is added.
pub fn watch(o: &Obj) {
    let users = o.engine().provided_or(Users::default);
    let mut all = users.all.borrow_mut();
    if all.len() >= users.prune_at.get().max(64) {
        all.retain(|u| u.upgrade().is_some());
        users.prune_at.set(all.len() * 2);
    }
    all.push(o.downgrade());
}

fn added(e: &Engine) {
    let users = e.provided_or(Users::default);
    let all = users.all.borrow().clone();
    for o in all.iter().filter_map(WeakObj::upgrade) {
        if o.is_class(&crate::text::TEXT) {
            crate::text::fonts_changed(&o);
        } else if o.is_class(&crate::field::FIELD) {
            crate::field::publish(&o, false);
        } else {
            announce_metrics(&o);
        }
    }
}

struct Loader;

impl Native for Loader {
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot != loader::SOURCE {
            return;
        }
        let source = o.string(slot);
        if source.is_empty() {
            o.set(loader::STATUS, 0.0);
            return;
        }
        let url = match o.ctx() {
            Some(c) => resolve_url(c.doc().url(), &source),
            None => source.to_string(),
        };
        // Opening a pipe would wait for its writer.
        let face = crate::decode::path(&url).ok().filter(|p| p.is_file()).and_then(|p| {
            let (weight, italic) = style(&p).unwrap_or((400, false));
            #[cfg(feature = "test-delays")]
            dux_engine::delays::pause(dux_engine::delays::Site::Font);
            let name = host::text(o.engine())?.add_font_file(&p).ok()?.into_iter().next()?;
            Some(FontSpec { families: vec![name.into()], weight, italic, ..FontSpec::default() })
        });
        match face {
            Some(font) => {
                o.set(loader::NAME, font.families[0].clone());
                o.set(loader::FONT, Value::Font(Rc::new(Font { given: part::FAMILY, ..font.into() })));
                o.set(loader::STATUS, 1.0);
                added(o.engine());
            }
            None => {
                o.set(loader::NAME, "");
                o.warn(&format!("Cannot load font: \"{url}\""));
                o.set(loader::STATUS, 3.0);
            }
        }
    }
}

/// The weight and slant a font file gives itself in its `OS/2` table.
fn style(file: &Path) -> Option<(u16, bool)> {
    let mut file = File::open(file).ok()?;
    let mut read = |at: u32, n: usize| {
        let mut b = vec![0; n];
        file.seek(SeekFrom::Start(at.into())).ok()?;
        file.read_exact(&mut b).ok()?;
        Some(b)
    };
    let u16_at = |b: &[u8], i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
    let tables = usize::from(u16_at(&read(4, 2)?, 0));
    let all = read(12, tables * 16)?;
    let entry = all.as_chunks::<16>().0.iter().find(|e| e.starts_with(b"OS/2"))?;
    let table = read(u32::from_be_bytes([entry[8], entry[9], entry[10], entry[11]]), 64)?;
    Some((u16_at(&table, 4), u16_at(&table, 62) & 1 != 0))
}

struct Metrics;

impl Native for Metrics {
    fn begin(&self, o: &Obj) {
        watch(o);
    }

    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        announce_metrics(o);
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        let Some(t) = host::text(o.engine()) else { return 0.0.into() };
        let m = t.metrics(&font(o, metrics::FONT));
        Value::Number(match slot {
            metrics::ASCENT => m.ascent,
            metrics::DESCENT => m.descent,
            metrics::HEIGHT => m.height,
            metrics::LEADING => m.leading,
            metrics::LINE_SPACING => m.line_spacing,
            metrics::MIN_LEFT => m.min_left_bearing,
            metrics::MIN_RIGHT => m.min_right_bearing,
            metrics::MAX_WIDTH => m.max_char_width,
            metrics::X_HEIGHT => m.x_height,
            metrics::AVERAGE_WIDTH => m.average_char_width,
            metrics::UNDERLINE => m.underline_position,
            metrics::OVERLINE => m.overline_position,
            metrics::STRIKE_OUT => m.strikeout_position,
            metrics::LINE_WIDTH => m.line_width,
            metrics::CAPITAL_HEIGHT => m.cap_height,
            _ => return Value::Undefined,
        })
    }
}

struct Info;

impl Native for Info {
    fn begin(&self, o: &Obj) {
        watch(o);
    }

    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        announce_metrics(o);
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        let font = font(o, info::FONT);
        let Some(t) = host::text(o.engine()) else { return Value::Undefined };
        let found = t.info(&font);
        match slot {
            info::FAMILY => found.family.into(),
            info::STYLE_NAME => found.style.into(),
            info::PIXEL_SIZE => dux_scene::whole_pixels(font.pixel_size).into(),
            info::POINT_SIZE => f64::from(dux_scene::whole_pixels(font.pixel_size) / pixels_per_point()).into(),
            info::ITALIC => found.italic.into(),
            info::WEIGHT => u32::from(found.weight).into(),
            info::BOLD => found.bold.into(),
            info::FIXED_PITCH => (t.advance("i", &font) == t.advance("W", &font)).into(),
            info::STYLE => f64::from(u8::from(found.italic)).into(),
            _ => Value::Undefined,
        }
    }
}

struct TextMetrics;

impl Native for TextMetrics {
    fn begin(&self, o: &Obj) {
        watch(o);
    }

    fn announced(&self, o: &Obj, slot: Slot) {
        if slot != text_metrics::RENDER_TYPE {
            announce_metrics(o);
        }
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        let (text, font) = (o.string(text_metrics::TEXT), font(o, text_metrics::FONT));
        let Some(t) = host::text(o.engine()) else {
            return match slot {
                text_metrics::ELIDED_TEXT => text.into(),
                text_metrics::BOUNDING_RECT | text_metrics::TIGHT_BOUNDING_RECT => Rect::default().into(),
                _ => 0.0.into(),
            };
        };
        match slot {
            text_metrics::ADVANCE_WIDTH => t.advance(&text, &font).into(),
            text_metrics::BOUNDING_RECT => bounding(&*t, &text, &font).into(),
            text_metrics::WIDTH => bounding(&*t, &text, &font).w.into(),
            text_metrics::HEIGHT => bounding(&*t, &text, &font).h.into(),
            text_metrics::TIGHT_BOUNDING_RECT => tight(&*t, &text, &font).into(),
            text_metrics::ELIDED_TEXT => {
                let mode = elide(o.num(text_metrics::ELIDE));
                elided(&*t, &text, &font, mode, o.num(text_metrics::ELIDE_WIDTH)).into()
            }
            _ => Value::Undefined,
        }
    }
}

fn announce_metrics(o: &Obj) {
    let all = if o.is_class(&FONT_METRICS) {
        metrics::ASCENT..=metrics::CAPITAL_HEIGHT
    } else if o.is_class(&FONT_INFO) {
        info::FAMILY..=info::STYLE
    } else {
        text_metrics::ADVANCE_WIDTH..=text_metrics::ELIDED_TEXT
    };
    all.for_each(|s| o.announce(s));
    if o.is_class(&TEXT_METRICS) {
        o.emit(text_metrics::METRICS, &[]);
    }
}

fn with_text(o: &Obj, a: &[Value], f: impl FnOnce(&dyn TextEngine, &str, &FontSpec) -> Value) -> R {
    // Measuring uses the current font without subscribing the caller to font changes.
    let font = font(o, metrics::FONT);
    Ok(host::text(o.engine()).map_or(Value::Undefined, |t| f(&*t, &a[0].text(), &font)))
}

fn fixed(v: f64) -> f64 {
    (v * 64.).round() / 64.
}

fn ink_left(text: &str, ink: Rect) -> f64 {
    if text.starts_with(char::is_whitespace) { 0. } else { fixed(ink.x).floor() }
}

// The Linux font engine reports the pixels covered by ink. PathText needs the
// fractional outline instead, so keep the rounding local to the two metrics APIs.
fn tight(t: &dyn TextEngine, text: &str, font: &FontSpec) -> Rect {
    let r = t.tight_bounds(text, font);
    if !cfg!(target_os = "linux") {
        return r;
    }
    if r.is_empty() {
        return Rect::new(0., 0., ink_right(t, text, font, r), 0.);
    }
    let x = ink_left(text, r);
    let y = fixed(r.y).floor();
    let right =
        if text.chars().nth(1).is_none() { fixed(r.right()).ceil() } else { ink_right(t, text.trim_end(), font, r) };
    Rect::new(x, y, right - x, fixed(r.bottom()).ceil() - y)
}

/// `QFontMetricsF::boundingRect`: the font's height, and the width up to the last pixel of ink.
fn bounding(t: &dyn TextEngine, text: &str, font: &FontSpec) -> Rect {
    if text.is_empty() {
        return Rect::default();
    }
    if let Some(r) = t.bounds(text, font) {
        return r;
    }
    let (m, ink) = (t.metrics(font), t.tight_bounds(&text.replace('\n', ""), font));
    let left = if cfg!(target_os = "linux") { ink_left(text, ink) } else { ink.x.floor().min(0.) };
    Rect::new(left, -m.ascent, ink_right(t, text, font, ink) - left, m.ascent + m.descent)
}

fn ink_right(t: &dyn TextEngine, text: &str, font: &FontSpec, ink: Rect) -> f64 {
    // Each letter's box takes whole pixels from where the letter starts. Only one of the last reaches furthest.
    let (mut exact, mut right) = (0.0f64, 0.0f64);
    for (at, c) in text.char_indices().rev().take(4) {
        let end = at + c.len_utf8();
        let letter = &text[at..end];
        let start = t.advance(&text[..end], font) - t.advance(letter, font);
        let reach = t.tight_bounds(letter, font).right().max(0.0);
        exact = exact.max(start + reach);
        let pixel = if cfg!(target_os = "linux") { fixed(reach) } else { reach };
        right = right.max(start + pixel.ceil());
    }
    if (exact - ink.right()).abs() > 0.05 && !text.ends_with(char::is_whitespace) && !text.contains('\n') {
        // A ligature is one letter.
        right = ink.right();
    }
    right.ceil()
}

pub fn elided(t: &dyn TextEngine, text: &str, font: &FontSpec, mode: Elide, width: f64) -> String {
    if mode == Elide::None || text.is_empty() {
        return text.into();
    }
    // A line break counts as a character here. A space takes as many bytes.
    let line: Rc<str> = text.replace('\n', " ").into();
    let mut request = TextRequest::new(line, font.clone());
    (request.elide, request.width) = (mode, Some(width));
    let l = t.layout(&request);
    if !l.truncated() {
        return text.into();
    }
    if t.advance("…", font) > width {
        return String::new();
    }
    // The carets of all that is left out are in one place, up to that before the last character.
    let at: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
    let count = at.len() - 1;
    let x = |i: usize| l.caret(i, Affinity::After).x;
    let gap = (0..count).filter(|i| (x(at[*i]) - x(at[i + 1])).abs() < 1e-6);
    let one = match mode {
        Elide::Left => 0,
        Elide::Right => count - 1,
        _ => count / 2,
    };
    let (from, to) = (gap.clone().min().unwrap_or(one), gap.max().map_or(one + 1, |i| (i + 2).min(count)));
    format!("{}…{}", &text[..at[from]], &text[at[to]..])
}

pub(crate) fn register(e: &Engine) {
    e.register(
        "QtQuick",
        &[],
        &[
            ("Font", &FONT),
            ("FontInfo", &FONT_INFO),
            ("FontLoader", &FONT_LOADER),
            ("FontMetrics", &FONT_METRICS),
            ("TextMetrics", &TEXT_METRICS),
        ],
    );
}

#[test]
fn first_metrics_read_can_settle_the_text_binding() {
    crate::fixture::create(
        "import QtQuick\nItem {
        property string label: 'hello'
        TextMetrics { id: metrics; text: label }
        property real measured: metrics.advanceWidth
    }",
    );
}
