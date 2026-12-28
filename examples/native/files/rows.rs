use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use dux_qt_runtime::native::engine::{Obj, Ty, Value};
use dux_qt_runtime::native::rune::{
    Align, Color, Cursor, Cx, Drag, El, Mods, Phase, Pixels, PointerPress, ScrollSpec, Span, SurfaceFit, TextStyle, Tx,
    col, el, memo, rich, row, text,
};
use dux_qt_runtime::native::{Events, Mount, Pictures, Property, QmlFunction, QmlModel, QmlView, Record, Size, Theme};

use crate::Palette;

const LIST: &str = "rows";
const DRAG_DISTANCE: f32 = 10.;
const SHIFT: i32 = 0x0200_0000;
const CONTROL: i32 = 0x0400_0000;

#[derive(Default)]
struct Paths(HashSet<Rc<str>>);

impl Property for Paths {
    const TYPE: Ty = Ty::Var;
    fn read(value: &Value) -> Self {
        Self(<Rc<[Rc<str>]>>::read(value).iter().cloned().collect())
    }
    fn value(&self) -> Value {
        self.0.iter().cloned().collect::<Rc<[Rc<str>]>>().value()
    }
}

#[derive(Default)]
struct Column {
    width: f32,
    is_at_end: bool,
}

impl Property for Column {
    const TYPE: Ty = Ty::Var;
    fn read(value: &Value) -> Self {
        let column = Record::read(value);
        Self { width: column.get("width"), is_at_end: column.get("isAtEnd") }
    }
    fn value(&self) -> Value {
        Value::Undefined
    }
}

struct Entry {
    path: Rc<str>,
    name: Rc<str>,
    cells: Rc<[Rc<str>]>,
    picture: String,
    glyph: String,
    is_folder: bool,
    is_hidden: bool,
    link: Option<&'static str>,
    warning: Option<&'static str>,
}

#[derive(Default)]
struct Shown {
    of: (u64, u64),
    entries: HashMap<usize, Rc<Entry>>,
}

#[derive(Clone, Copy, PartialEq, Hash)]
struct Look {
    is_selected: bool,
    is_cursor: bool,
    is_cut: bool,
    is_renaming: bool,
    is_target: bool,
}

#[derive(QmlView)]
#[qml(
    instant,
    signal fn row_pressed(index: i32, modifiers: i32),
    signal fn row_opened(index: i32),
    signal fn row_middle_pressed(index: i32),
    signal fn row_asked(index: i32, x: f32, y: f32, modifiers: i32),
    signal fn row_dragged(index: i32),
    method fn scroll_with(flickable: Value),
    method fn has_content(index: i32, x: f64, y: f64) -> bool
)]
pub struct FileRows {
    #[qml(model)]
    model: QmlModel,
    #[qml(function)]
    describe: QmlFunction,
    columns: Rc<[Column]>,
    selected: Paths,
    cut: Paths,
    cursor_path: Rc<str>,
    renaming_path: Rc<str>,
    target: i32,
    highlight: Rc<str>,
    row_height: f32,
    spacing: f32,
    lead: f32,
    padding: f32,
    gap: f32,
    column_gap: f32,
    icon_size: f32,
    name_size: f32,
    emblem_size: f32,
    emblem_inset: f32,
    has_chevrons: bool,
    can_drag: bool,
    opens_at_once: bool,
    #[qml(theme)]
    theme: Rc<Theme<Palette>>,
    #[qml(pictures)]
    pictures: Pictures,
    #[qml(events)]
    events: Events,
    #[qml(local)]
    shown: RefCell<Shown>,
    #[qml(local)]
    version: Cell<u64>,
}

fn qt_modifiers(mods: Mods) -> i32 {
    let bit = |is_held, bit| if is_held { bit } else { 0 };
    bit(mods.shift, SHIFT) | bit(mods.cmd, CONTROL)
}

fn scaled(style: TextStyle, size: f32) -> TextStyle {
    TextStyle { size, line_height: style.line_height * size / style.size, ..style }
}

fn found(name: &str, part: &str) -> Option<(usize, usize)> {
    if part.is_empty() {
        return None;
    }
    let part = part.to_lowercase();
    let starts = name.char_indices().map(|(at, _)| at);
    let ends = |from: usize| name[from..].char_indices().map(move |(at, c)| from + at + c.len_utf8());
    starts
        .filter(|&from| name[from..].to_lowercase().starts_with(&part))
        .find_map(|from| ends(from).find(|&to| name[from..to].to_lowercase().len() >= part.len()).map(|to| (from, to)))
}

impl FileRows {
    fn scroll_with(object: &Obj, flickable: Value) {
        if let Some(flickable) = flickable.as_object() {
            Mount::<Self>::scroll_in(object, LIST, &flickable);
        }
    }

    fn has_content(object: &Obj, index: i32, x: f64, y: f64) -> bool {
        let place = |part: &str| Mount::<Self>::place_of(object, &format!("{part}-{index}"));
        let Some(row) = place("row") else { return false };
        let slack = Mount::<Self>::inspect(object, |s| s.theme.tokens.slack).unwrap_or_default();
        ["icon", "name", "chevron"].into_iter().filter_map(place).any(|part| {
            let (x, y) = (x + row.x - part.x, y + row.y - part.y);
            (-slack..=part.w + slack).contains(&x) && (-slack..=part.h + slack).contains(&y)
        })
    }

    fn entry(&self, index: usize) -> Rc<Entry> {
        let mut shown = self.shown.borrow_mut();
        let of = (self.model.revision(), self.describe.revision());
        if shown.of != of {
            *shown = Shown { of, ..Shown::default() };
        }
        shown.entries.entry(index).or_insert_with(|| Rc::new(self.read(index))).clone()
    }

    fn read(&self, index: usize) -> Entry {
        let is = |role| self.model.get::<bool>(index, role);
        let described = self.describe.call::<Record>(&[Value::from(index as f64)]);
        let link = if is("symlinkBroken") { "link_off" } else { "link" };
        let warning = match (is("unreadable"), is("untrusted")) {
            (true, _) => Some("lock"),
            (_, true) => Some("warning"),
            _ => None,
        };
        Entry {
            path: self.model.get(index, "path"),
            name: described.get("name"),
            cells: described.get("cells"),
            picture: described.get("picture"),
            glyph: described.get("glyph"),
            is_folder: is("isDir"),
            is_hidden: is("hidden"),
            link: is("isSymlink").then_some(link),
            warning,
        }
    }

    fn emblem(&self, name: &'static str, ink: Color) -> El {
        let colors = &self.theme.tokens;
        let font = scaled(self.theme.icon, self.emblem_size - colors.slack as f32);
        row()
            .size(self.emblem_size, self.emblem_size)
            .center()
            .radius(self.emblem_size / 2.)
            .fill(colors.emblem)
            .child(text(name).font(font).color(ink))
    }

    fn picture(&self, entry: &Entry) -> Option<Pixels> {
        let size = f64::from(self.icon_size);
        self.pictures.get(&entry.picture, Size::new(size, size))
    }

    fn icon(&self, index: usize, entry: &Entry, look: Look, ink: Color, picture: Option<Pixels>) -> El {
        let colors = &self.theme.tokens;
        let glyph_ink = if entry.is_folder && !look.is_selected { colors.accent } else { ink };
        let glyph = (!entry.glyph.is_empty())
            .then(|| text(entry.glyph.clone()).font(scaled(self.theme.icon, self.icon_size)).color(glyph_ink));
        let inset = Some(self.emblem_inset);
        let link_ink = if entry.link == Some("link_off") { colors.error } else { colors.faint };
        let icon = row()
            .key(format!("icon-{index}"))
            .size(self.icon_size, self.icon_size)
            .center()
            .opacity(if look.is_cut || entry.is_hidden { colors.pending } else { 1. })
            .children(glyph)
            .children(entry.link.map(|name| self.emblem(name, link_ink).pin(inset, None, None, inset)))
            .children(entry.warning.map(|name| self.emblem(name, colors.error).pin(None, None, inset, inset)));
        match picture {
            Some(picture) => icon.pixels_fit(&picture, SurfaceFit::Fit),
            None => icon,
        }
    }

    fn name(&self, index: usize, entry: &Entry, look: Look, ink: Color) -> El {
        let font = scaled(self.theme.body, self.name_size);
        let mark = if look.is_selected { ink } else { self.theme.tokens.accent };
        let name = match found(&entry.name, &self.highlight) {
            Some((from, to)) => rich(entry.name.to_string(), vec![Span::new(from, to).weight(700.).color(mark)]),
            None => text(entry.name.clone()),
        };
        name.key(format!("name-{index}"))
            .font(font)
            .color(ink)
            .max_lines(1)
            .elide_middle()
            .min_w(0.)
            .shrink()
            .mb(self.half_point(font))
            .opacity(if look.is_cut { self.theme.tokens.pending } else { 1. })
    }

    /// Quick rounds a centred text up to the whole point above it.
    fn half_point(&self, font: TextStyle) -> f32 {
        (self.row_height - font.line_height).rem_euclid(2.)
    }

    fn cells(&self, entry: &Entry, ink: Color) -> impl Iterator<Item = El> {
        let font = self.theme.tokens.faces.small;
        self.columns.iter().enumerate().map(move |(at, column)| {
            text(entry.cells.get(at).cloned().unwrap_or_default())
                .font(font)
                .mb(self.half_point(font))
                .color(ink)
                .truncate()
                .w(column.width)
                .align(if column.is_at_end { Align::End } else { Align::Start })
        })
    }

    fn row(&self, index: usize, entry: &Entry, look: Look, picture: Option<Pixels>) -> El {
        let colors = &self.theme.tokens;
        let at = index as i32;
        let (fill, ink, faint) = match look {
            Look { is_selected: true, .. } => (colors.selected, colors.on_selected, colors.on_selected),
            Look { is_target: true, .. } => (colors.target, colors.on_target, colors.faint),
            _ => (Color::TRANSPARENT, colors.ink, colors.faint),
        };
        let chevron = (entry.is_folder && self.has_chevrons)
            .then(|| text("chevron_right").key(format!("chevron-{index}")).font(colors.faces.chevron).color(faint));
        let name = (!look.is_renaming).then(|| self.name(index, entry, look, ink));
        let ring = (look.is_cursor && !look.is_renaming).then(|| {
            let inset = Some(colors.ring_offset);
            el().pin(inset, inset, inset, inset)
                .radius((colors.rounding - colors.ring_offset).max(0.))
                .border(colors.ring_width, colors.ring)
        });
        let surface = row()
            .key(format!("row-{index}"))
            .w_full()
            .h(self.row_height)
            .px(self.padding)
            .gap(self.column_gap)
            .items_center()
            .radius(colors.rounding)
            .fill(fill)
            .children(ring)
            .child(
                row()
                    .grow(1.)
                    .min_w(0.)
                    .gap(self.gap)
                    .items_center()
                    .child(self.icon(index, entry, look, ink, picture))
                    .children(name),
            )
            .child(row().gap(self.column_gap).items_center().children(chevron).children(self.cells(entry, faint)))
            .role("button")
            .label(entry.path.rsplit('/').next().unwrap_or_default())
            .a11y_selected(look.is_selected);
        if look.is_renaming {
            return surface;
        }
        let surface = surface
            .hover(ink.alpha(colors.hover))
            .press(ink.alpha(colors.press))
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut Self, tx: &mut Tx| s.row_pressed(at, qt_modifiers(tx.mods())))
            .on_middle_press(move |s: &mut Self| s.row_middle_pressed(at))
            .on_secondary_press(move |s: &mut Self, p: PointerPress, tx: &mut Tx| {
                s.row_asked(at, p.x, p.y, qt_modifiers(tx.mods()));
            });
        let surface =
            if self.opens_at_once { surface } else { surface.on_double_press(move |s: &mut Self| s.row_opened(at)) };
        if !self.can_drag {
            return surface;
        }
        surface.on_drag(move |s: &mut Self, drag: &mut Drag, _| {
            let is_new = drag.phase == Phase::Move && drag.data == 0. && drag.dx.hypot(drag.dy) >= DRAG_DISTANCE;
            if is_new {
                drag.data = 1.;
                s.row_dragged(at);
            }
        })
    }

    fn look(&self, index: usize, path: &Rc<str>) -> Look {
        Look {
            is_selected: self.selected.0.contains(path),
            is_cursor: self.cursor_path == *path,
            is_cut: self.cut.0.contains(path),
            is_renaming: self.renaming_path == *path,
            is_target: self.target == index as i32,
        }
    }

    fn slot(&self, index: usize) -> El {
        let entry = self.entry(index);
        let look = self.look(index, &entry.path);
        let picture = self.picture(&entry);
        let version = (self.version.get(), index, look, picture.is_some());
        memo(&*entry.path, version, || col().w_full().pb(self.spacing).child(self.row(index, &entry, look, picture)))
    }

    /// What all rows depend on. A row whose version stays is not built again.
    fn hash_all(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        let sizes = [self.row_height, self.spacing, self.padding, self.gap, self.column_gap, self.icon_size];
        let more = [self.name_size, self.emblem_size, self.emblem_inset];
        let widths = self.columns.iter().map(|column| column.width);
        sizes.into_iter().chain(more).chain(widths).for_each(|size| size.to_bits().hash(&mut hasher));
        (self.model.revision(), self.describe.revision(), &self.highlight).hash(&mut hasher);
        (self.has_chevrons, self.can_drag, self.opens_at_once, Rc::as_ptr(&self.theme)).hash(&mut hasher);
        hasher.finish()
    }

    fn render(&self, _: &mut Cx<Self>) -> El {
        self.version.set(self.hash_all());
        let rows = col()
            .w_full()
            .no_scroll_anchor()
            .virtual_rows(
                self.model.len(),
                self.row_height + self.spacing,
                |s: &Self, index| s.model.get::<String>(index, "path").into(),
                Self::slot,
            )
            .virtual_overscan(0.3, 0.1);
        col()
            .key(LIST)
            .w_full()
            .h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().pt(self.lead).child(rows))
    }
}
