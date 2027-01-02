//! Formatted text in a `TextEdit`: HTML and Markdown on their way in and out, links and pictures.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;

use dux_engine::{
    Font, Obj, Value,
    link::resolve_url,
    valuetype::{base_font, pixels_per_point},
};
use dux_scene::{Clipboard, Color, HAlign, Point, TextEngine, TextRequest};

use crate::edit::{self, Editor, How};
use crate::field::{self, field as f, publish, read, state};
use crate::field_view::{Page, View};
use crate::pictures::{Pictures, Roomy};
use crate::rich::{self, AFTER_TABLE, Block, CELL, Document, SizeBy};
use crate::text_edit::{TEXT_EDIT, text_edit as e};
use crate::{fonts, image, styled};

const LINK: Color = Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 };

/// What `text` is written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Format {
    #[default]
    Plain,
    Html,
    Markdown,
}

#[derive(Default)]
pub struct State {
    format: Cell<Format>,
    /// `text` as it was given, until the item is complete.
    raw: RefCell<Option<Rc<str>>>,
    /// The room around its paragraphs.
    gap: Cell<f64>,
    /// How often that was.
    given: Cell<u32>,
    /// The one `text` was last written from.
    told: RefCell<Option<Rc<Document>>>,
    pictures: Pictures,
    /// The document with room for its pictures, what their addresses were resolved against and the engine's epoch.
    roomy: RefCell<Option<(Roomy, String, u64)>>,
    hovered: RefCell<Rc<str>>,
    /// The link the mouse button went down on.
    pressed: RefCell<Option<Rc<str>>>,
}

fn my(o: &Obj) -> &State {
    &state(o).rich
}

pub fn is_rich(o: &Obj) -> bool {
    my(o).format.get() != Format::Plain
}

/// The size the item's font was given in points.
fn points(o: &Obj) -> Option<f64> {
    match o.get(f::FONT) {
        Value::Font(f) => f.points,
        _ => None,
    }
}

fn parse(o: &Obj, format: Format, text: &str, whole: bool) -> Document {
    let font = fonts::font(o, f::FONT);
    match format {
        Format::Plain => Document::plain(&edit::unix(text), &font),
        Format::Html => rich::html(text, &font, LINK),
        Format::Markdown => {
            // With a size in pixels only what is put into a text has room around its paragraphs, by the application's
            // font.
            let points = points(o).or_else(|| base_font().points.filter(|_| !whole));
            let gap = rich::paragraph_gap(points);
            if whole {
                my(o).gap.set(gap)
            }
            rich::markdown(text, &font, LINK, gap)
        }
    }
}

fn load(o: &Obj, format: Format, text: &str) {
    let my = my(o);
    my.format.set(format);
    my.pictures.renew();
    my.roomy.take();
    let s = state(o);
    if format == Format::Plain {
        s.editor.borrow_mut().set_text(edit::unix(text).into_owned());
    } else {
        let doc = parse(o, format, text, true);
        s.editor.borrow_mut().set_rich(doc);
        crate::scene::set_hovers(o, true);
    }
}

/// Another text from outside, in the format the item has. `false` if it is outdated by now: a handler set another.
pub fn set_text(o: &Obj, text: &str) -> bool {
    if !o.is_complete() {
        my(o).given.update(|n| n.wrapping_add(1));
    }
    give(o, text)
}

fn give(o: &Obj, text: &str) -> bool {
    let format = || match o.num(e::FORMAT) as i32 {
        1 => Format::Html,
        3 => Format::Markdown,
        2 if styled::is_markup(text) => Format::Html,
        _ => Format::Plain,
    };
    if !o.is_complete() {
        // The bindings of the format and the font can wait for who reads them, and then handlers run. They read this
        // text, and may set another.
        let (my, s) = (my(o), state(o));
        let (given, raw) = (my.given.get(), Rc::<str>::from(text));
        my.raw.replace(Some(raw.clone()));
        let known = s.text.replace(Some(raw.into()));
        if format() != Format::Plain {
            fonts::font(o, f::FONT);
        }
        if my.given.get() != given {
            return false;
        }
        s.text.replace(known);
    }
    load(o, format(), text);
    true
}

/// Reads the text again when `textFormat` is another.
pub fn set_format(o: &Obj) {
    let my = my(o);
    let doc = read(o, |e| e.doc().filter(|_| o.is_complete()).cloned());
    match (doc, my.format.get(), o.num(e::FORMAT) as i32) {
        (Some(d), Format::Html, 3) => load(o, Format::Markdown, &rich::to_markdown(&d)),
        (Some(d), Format::Markdown, 1) => {
            my.format.set(Format::Html);
            my.told.take();
            state(o).editor.borrow_mut().set_rich((*d).clone());
        }
        // It stays Markdown until there is another text.
        (Some(_), Format::Markdown, 2) => {}
        _ => {
            // Reading it can have a font come that sets the text.
            let raw = my.raw.borrow().clone();
            let text = raw.unwrap_or_else(|| o.string(f::TEXT));
            give(o, &text);
        }
    }
    publish(o, false);
}

/// `text` is as written from now on. Whoever listens hears of it once, from the field.
pub fn complete(o: &Obj) {
    let (my, raw) = (my(o), my(o).raw.take());
    // The font can have come after the text.
    if let Some(raw) = raw
        && my.format.get() == Format::Markdown
        && my.gap.get() != rich::paragraph_gap(points(o))
    {
        load(o, Format::Markdown, &raw)
    }
    if !state(o).is_line() {
        written(o);
        // It is made when it is read.
        state(o).text.take();
    }
}

/// What became of `text` since the last time.
pub enum Written {
    Same,
    /// It is still what was given.
    Given(Value),
    /// Its formats may have changed too, which [`text`] doesn't show for a plain one.
    Anew,
}

/// Gives formatted text the item's font, and tells whether `text` has to be written anew.
pub fn written(o: &Obj) -> Written {
    let (s, my) = (state(o), my(o));
    if let Some(raw) = my.raw.borrow().clone() {
        return Written::Given(raw.into());
    }
    let doc = read(o, |e| e.doc().cloned());
    let told = my.told.borrow().clone();
    let changed = match (&doc, &told) {
        (None, None) => return Written::Same,
        (Some(a), Some(b)) => !Rc::ptr_eq(a, b),
        _ => true,
    };
    let font = fonts::font(o, f::FONT);
    if let Some(old) = doc.filter(|d| d.base != font) {
        let mut new = (*old).clone();
        new.rebase(&font);
        s.editor.borrow_mut().set_doc(new);
    }
    my.told.replace(read(o, |e| e.doc().cloned()));
    if changed { Written::Anew } else { Written::Same }
}

/// `text` as it is to be read. Of a long one with formats that takes much longer than an edit, so only who reads it
/// has it written, as in Qt.
pub fn text(o: &Obj) -> Value {
    if !is_rich(o) {
        return read(o, |e| e.text().into());
    }
    // Reading the font can have handlers run.
    let points = points(o);
    read(o, |e| match (e.doc(), my(o).format.get()) {
        (Some(d), Format::Html) => rich::to_html(d, points).into(),
        (Some(d), Format::Markdown) => rich::to_markdown(d).into(),
        _ => e.text().into(),
    })
}

/// As QML has the text of a range: signs stand for the ends of blocks and cells.
pub fn part(o: &Obj, range: Range<usize>) -> String {
    if range.is_empty() {
        return String::new();
    }
    let part = read(o, |e| {
        let cells = e.doc().and_then(|d| d.text_of_cells(&range));
        cells.unwrap_or_else(|| e.text()[range].to_owned())
    });
    if is_rich(o) { part.replace('\n', "\u{2029}") } else { part }
}

/// Text for others, without such signs.
pub fn plain(text: &str) -> String {
    text.replace([CELL, AFTER_TABLE, '\u{2028}'], "\n").replace('\u{a0}', " ").replace('\u{fffc}', "")
}

/// `getFormattedText`.
pub fn formatted(o: &Obj, range: Range<usize>) -> String {
    let part = read(o, |e| e.doc().filter(|_| !range.is_empty()).map(|d| d.slice(range.clone())));
    match (part, my(o).format.get()) {
        (Some(d), Format::Html) => rich::fragment(&d),
        (Some(d), Format::Markdown) => rich::to_markdown(&d),
        _ => read(o, |e| e.text()[range].to_owned()),
    }
}

// Editing

/// Does what [`field::replace`] does with formatted text: `with` looks like what is around it. `false` without any.
pub fn replace(o: &Obj, range: Range<usize>, with: &str, kind: How, aside: bool) -> bool {
    let mut e = state(o).editor.borrow_mut();
    let Some(doc) = e.doc().cloned() else { return false };
    let mut doc = (*doc).clone();
    let look = doc.look_at(if aside || range.is_empty() { range.start } else { e.cursor() });
    let gone = doc.remove(range);
    if !with.is_empty() {
        doc.write(gone.start, with, &look);
    }
    let caret = (!aside).then_some(gone.start + with.len());
    e.rewrite(doc, gone, caret, kind);
    true
}

/// Puts formatted text in the place of a range.
fn insert(o: &Obj, range: Range<usize>, new: Document, kind: How, aside: bool) {
    let mut e = state(o).editor.borrow_mut();
    let mut doc = e.doc().map_or_else(|| Document::plain(e.text(), &new.base), |d| (**d).clone());
    let gone = doc.remove(range);
    let before = doc.len();
    doc.insert(gone.start, new);
    let caret = (!aside).then(|| gone.start + doc.len() - before);
    e.rewrite(doc, gone, caret, kind);
}

/// `insert()`, which reads its text in the format there is.
pub fn insert_text(o: &Obj, at: usize, text: &str) {
    let new = parse(o, my(o).format.get(), text, false);
    insert(o, at..at, new, How::Insert, true);
}

/// `append()`: a block like the last one.
pub fn append(o: &Obj, text: &str) {
    let new = parse(o, my(o).format.get(), text, false);
    let mut e = state(o).editor.borrow_mut();
    let Some(mut doc) = e.doc().map(|d| (**d).clone()) else { return };
    let len = e.text().len();
    let mut at = len;
    if len > 0 {
        let look = doc.look_at(len);
        doc.write(len, "\n", &look);
        at += 1;
    }
    doc.insert(at, new);
    e.rewrite(doc, len..len, None, How::Single);
}

/// What Backspace does at the start of a list's item or an indented block.
pub fn outdent(o: &Obj) -> bool {
    let mut e = state(o).editor.borrow_mut();
    let Some(mut doc) = e.doc().map(|d| (**d).clone()) else { return false };
    let found = doc.outdent(e.cursor());
    if found {
        e.restyle(doc);
    }
    found
}

/// Keys don't erase what is between cells and around tables.
pub fn holds_table_edge(o: &Obj, range: Range<usize>) -> bool {
    is_rich(o) && read(o, |e| e.text()[range].contains([CELL, AFTER_TABLE]))
}

pub fn copy(o: &Obj, to: &dyn Clipboard) {
    let range = read(o, Editor::selection);
    let text = plain(&read(o, |e| e.text()[range.clone()].to_owned()));
    let doc = read(o, |e| e.doc().map(|d| d.slice(range)));
    let html = doc.map(|d| rich::fragment(&d)).unwrap_or_default();
    to.set(vec![("text/plain".into(), text.into_bytes()), ("text/html".into(), html.into_bytes())]);
}

/// Whether there was formatted text to paste.
pub fn paste(o: &Obj, from: &dyn Clipboard) -> bool {
    // Another program has to answer, so it is only asked for what the field can take.
    let Some(html) = is_rich(o).then(|| from.data("text/html")).flatten().filter(|h| !h.is_empty()) else {
        return false;
    };
    let new = parse(o, Format::Html, &String::from_utf8_lossy(&html), false);
    insert(o, read(o, Editor::selection), new, How::Paste, false);
    true
}

// Layout and the mouse

/// `None` for text without formats.
pub fn page(o: &Obj, t: &dyn TextEngine, view: &View, base: &TextRequest, room: f64) -> Option<Page> {
    let mut doc = read(o, |e| e.doc().cloned())?;
    if !view.preedit.is_empty() {
        let mut composed = (*doc).clone();
        let mut look = composed.look_at(view.cursor);
        look.font.underline = true;
        composed.write(view.cursor, &view.preedit, &look);
        doc = Rc::new(composed);
    }
    let before = field::take_page(o);
    if !doc.blocks.has_images() {
        return Some(Page::of_document(&doc, t, base, room, before, &[]));
    }
    let my = my(o);
    let (from, epoch) = (image::resolve(o, &o.string(e::BASE_URL)), t.epoch());
    let arrived = |o: &Obj| {
        self::my(o).roomy.take();
        publish(o, false);
    };
    let last = my.roomy.take().filter(|r| r.1 == from && r.2 == epoch).map(|r| r.0);
    let roomy =
        Roomy::new(doc, t, last, |n, source, size| my.pictures.get(o, n, &resolve_url(&from, source), size, arrived));
    let page = Page::of_document(&roomy.doc, t, base, room, before, &roomy.ink);
    my.roomy.replace(Some((roomy, from, epoch)));
    Some(page)
}

pub fn link_at(o: &Obj, p: Point) -> Option<Rc<str>> {
    if !is_rich(o) {
        return None;
    }
    let page = field::page(o)?;
    let from = field::origin(o);
    page.link_at(Point::new(p.x - from.x, p.y - from.y))
}

/// The mouse is at a point, or gone.
pub fn hover(o: &Obj, at: Option<Point>) {
    if !o.is_class(&TEXT_EDIT) {
        return;
    }
    let link = at.and_then(|p| link_at(o, p)).unwrap_or_default();
    if *my(o).hovered.borrow() == link {
        return;
    }
    my(o).hovered.replace(link.clone());
    crate::text_edit::set_cursor(o, !link.is_empty());
    o.set(e::HOVERED_LINK, link.clone());
    o.emit(e::LINK_HOVERED, &[link.into()]);
}

pub fn press(o: &Obj, at: Point) {
    my(o).pressed.replace(link_at(o, at));
}

/// Follows the link that was pressed. Selecting text from it is no click.
pub fn release(o: &Obj, at: Option<Point>) {
    let from = my(o).pressed.take();
    let to = at.and_then(|p| Some((link_at(o, p)?, field::at(o, p, true))));
    if let Some((link, at)) = to.filter(|(l, _)| from.as_ref() == Some(l)) {
        // The caret leaves it, as Qt has it.
        let end = read(o, |e| e.doc().map_or(at, |d| d.link_end(at)));
        field::select(o, end, end);
        o.emit(e::LINK_ACTIVATED, &[link.into()]);
    }
}

/// How the text around a place looks: its font, colour and alignment.
pub fn format_at(o: &Obj, at: usize) -> (Value, Color, HAlign) {
    let (look, align) = read(o, |e| match e.doc() {
        Some(d) => (Some(d.look_at(at)), d.blocks[d.locate(at).0].align),
        None => (None, None),
    });
    let font = match (o.get(f::FONT), &look) {
        (Value::Font(own), Some(l)) => {
            let points = match l.size {
                SizeBy::Base => own.points,
                SizeBy::Points => Some(f64::from(l.font.pixel_size) / f64::from(pixels_per_point())),
                _ => None,
            };
            Value::Font(Rc::new(Font { spec: Rc::new(l.font.clone()), points, ..(*own).clone() }))
        }
        (own, _) => own,
    };
    // Without a colour of its own it isn't that of the item, but black.
    let color = look.and_then(|l| l.color).unwrap_or(Color::BLACK);
    (font, color, align.unwrap_or(HAlign::Left))
}

pub fn set_font(o: &Obj, range: Range<usize>, font: &Font) {
    restyle(o, range, |doc, range| {
        let base = doc.base.clone();
        doc.restyle(range, |look| {
            if font.pixel_size != look.font.pixel_size {
                look.size = match font.points {
                    _ if font.pixel_size == base.pixel_size => SizeBy::Base,
                    Some(_) => SizeBy::Points,
                    None => SizeBy::Pixels,
                };
            }
            look.set_font(&font.spec, &base);
        });
    });
}

pub fn set_color(o: &Obj, range: Range<usize>, color: Option<Color>) {
    restyle(o, range, |doc, range| doc.restyle(range, |look| look.color = color));
}

pub fn set_align(o: &Obj, range: Range<usize>, align: HAlign) {
    restyle(o, range, |doc, range| doc.reformat(range, |b: &mut Block| b.align = Some(align)));
}

/// Changes the formats in a range, or of the word at an empty one.
fn restyle(o: &Obj, mut range: Range<usize>, change: impl FnOnce(&mut Document, Range<usize>)) {
    let font = fonts::font(o, f::FONT);
    {
        let mut e = state(o).editor.borrow_mut();
        if range.is_empty() {
            range = e.word_at(range.start);
        }
        let mut doc = e.doc().map_or_else(|| Document::plain(e.text(), &font), |d| (**d).clone());
        let old = doc.clone();
        change(&mut doc, range);
        if doc == old {
            return;
        }
        e.restyle(doc);
    }
    publish(o, false);
}

// Files

/// What a file's name says it is.
fn format(path: &Path) -> Format {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html" | "htm") => Format::Html,
        Some("md" | "markdown") => Format::Markdown,
        _ => Format::Plain,
    }
}

/// Shows the contents of a file. They count as modified until the caller says otherwise.
pub fn load_file(o: &Obj, path: &Path, text: &str) {
    let format = if o.num(e::FORMAT) == 0.0 { Format::Plain } else { format(path) };
    state(o).drop_preedit();
    my(o).raw.take();
    load(o, format, text);
    state(o).editor.borrow_mut().set_modified(true);
    publish(o, false);
}

/// What to write to a file.
pub fn for_file(o: &Obj, path: &Path) -> String {
    let font = fonts::font(o, f::FONT);
    let doc = read(o, |e| e.doc().map_or_else(|| Document::plain(e.text(), &font), |d| (**d).clone()));
    match format(path) {
        Format::Html => rich::to_html(&doc, None),
        Format::Markdown => rich::to_markdown(&doc),
        _ => plain(&doc.flat()),
    }
}
