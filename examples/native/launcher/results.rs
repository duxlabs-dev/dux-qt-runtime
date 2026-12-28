use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use dux_qt_runtime::native::engine::{Obj, Ty, Value};
use dux_qt_runtime::native::rune::{
    Align, Color, Cursor, Cx, Drag, El, Phase, PointerPress, ScrollSpec, Span, SurfaceFit, TextStyle, col, rich, row,
    text,
};
use dux_qt_runtime::native::{
    self, Events, Mount, Pictures, Property, QmlFunction, QmlModel, QmlView, Record, Size, Theme,
};

use super::Palette;

#[derive(Default, Clone, Copy)]
struct Section {
    first: usize,
    count: usize,
    columns: usize,
    lead: f32,
    pitch: f32,
    width: f32,
    icon: f32,
    grid: bool,
    bare: bool,
}

impl Property for Section {
    const TYPE: Ty = Ty::Var;

    fn read(value: &Value) -> Self {
        let group = Record::read(value);
        let index = |name| group.get::<i32>(name).max(0) as usize;
        Self {
            first: index("first"),
            count: index("count"),
            columns: index("columns").max(1),
            lead: group.get("lead"),
            pitch: group.get("pitch"),
            width: group.get("cellWidth"),
            icon: group.get("icon"),
            grid: group.get("grid"),
            bare: group.get("bare"),
        }
    }

    fn value(&self) -> Value {
        Value::Undefined
    }
}

struct Entry {
    id: Rc<str>,
    item: Record,
    name: String,
    subtitle: String,
    marked_name: String,
    marked_subtitle: String,
    pinned: bool,
    app: bool,
}

impl Entry {
    fn new(item: Record) -> Self {
        let rich = item.get::<bool>("_hRich");
        let markup = |field| if rich { item.get::<String>(field) } else { String::new() };
        Self {
            id: item.get("id"),
            name: item.get("name"),
            subtitle: item.get("subtitle"),
            marked_name: markup("_hName"),
            marked_subtitle: markup("_hSub"),
            pinned: item.get("pinned"),
            app: item.get::<String>("type") == "app",
            item,
        }
    }
}

struct Decoration {
    picture: String,
    symbol: String,
    unicode: String,
    scale: f32,
    badge: String,
    source: String,
    show_icon: bool,
    description: bool,
}

impl Decoration {
    fn new(info: Record) -> Self {
        Self {
            picture: info.get("picture"),
            symbol: info.get("symbol"),
            unicode: info.get("unicode"),
            scale: info.get("scale"),
            badge: info.get("badge"),
            source: info.get("sourceBadge"),
            show_icon: info.get("showIcon"),
            description: info.get("description"),
        }
    }
}

#[derive(Default)]
struct Shown {
    revision: u64,
    previous: HashMap<Rc<str>, Rc<Entry>>,
    current: HashMap<usize, Rc<Entry>>,
    decorations: HashMap<usize, Rc<Decoration>>,
    decoration_revision: u64,
}

impl Shown {
    fn refresh(&mut self, model: &QmlModel, decorate: &QmlFunction) {
        if self.revision != model.revision() {
            self.previous.clear();
            self.previous.extend(self.current.drain().map(|(_, entry)| (entry.id.clone(), entry)));
            self.revision = model.revision();
            self.decorations.clear();
        }
        if self.decoration_revision != decorate.revision() {
            self.decoration_revision = decorate.revision();
            self.decorations.clear();
        }
    }

    fn read(&mut self, view: &Results, index: usize) -> (Rc<Entry>, Rc<Decoration>) {
        let entry = self.current.entry(index).or_insert_with(|| {
            let item = view.model.get::<Record>(index, "item");
            self.previous
                .remove(&item.get::<Rc<str>>("id"))
                .filter(|old| old.item.value().same(&item.value()))
                .unwrap_or_else(|| Rc::new(Entry::new(item)))
        });
        let decoration = self.decorations.entry(index).or_insert_with(|| {
            let info = view.decorate.call(&[Value::from(index as f64)]);
            Rc::new(Decoration::new(info))
        });
        (entry.clone(), decoration.clone())
    }
}

#[derive(QmlView)]
#[qml(
    instant,
    method fn scroll_with(flickable: Value),
    signal fn activated(index: i32),
    signal fn context_requested(index: i32, x: f32, y: f32),
    signal fn pointer_moved(),
    signal fn grabbed(index: i32, x: f32, y: f32),
    signal fn dragging(x: f32, y: f32),
    signal fn released(cancelled: bool)
)]
pub struct Results {
    #[qml(model)]
    model: QmlModel,
    #[qml(function)]
    decorate: QmlFunction,
    sections: Rc<[Section]>,
    selected: i32,
    lifted: i32,
    target_index: i32,
    can_drag: bool,
    drag_opacity: f32,
    keyboard: bool,
    padding: f32,
    gap: f32,
    tile_gap: f32,
    label_baseline: f32,
    surface: native::Color,
    #[qml(theme)]
    theme: Rc<Theme<Palette>>,
    #[qml(pictures)]
    pictures: Pictures,
    #[qml(local)]
    shown: RefCell<Shown>,
    #[qml(events)]
    events: Events,
}

fn plain_length(html: &str) -> usize {
    let mut length = 0;
    let mut rest = html;
    while let Some((before, entity)) = rest.split_once('&') {
        let Some((_, after)) = entity.split_once(';') else { break };
        length += before.len() + 1;
        rest = after;
    }
    length + rest.len()
}

fn marked(value: &str, html: &str) -> Option<(usize, usize)> {
    let (prefix, rest) = html.split_once("<b>")?;
    let (which, _) = rest.split_once("</b>")?;
    let start = plain_length(prefix);
    let end = start + plain_length(which);
    value.get(start..end).filter(|s| !s.is_empty()).map(|_| (start, end))
}

fn label(value: &str, html: &str, font: TextStyle, ink: Color) -> El {
    let line = match marked(value, html) {
        Some((start, end)) => rich(value.to_owned(), vec![Span::new(start, end).weight(700.)]),
        None => text(value.to_owned()),
    };
    line.font(font).color(ink)
}

fn scaled(font: TextStyle, size: f32) -> TextStyle {
    TextStyle { size, line_height: font.line_height * size / font.size, ..font }
}

impl Results {
    fn scroll_with(object: &Obj, flickable: Value) {
        if let Some(view) = flickable.as_object() {
            Mount::<Self>::scroll_in(object, "results", &view);
        }
    }

    fn icon(&self, size: f32, decoration: &Decoration, name: &str, ink: Color) -> El {
        let palette = &self.theme.tokens;
        let base = row().size(size, size).center();
        let symbol = &decoration.symbol;
        if !symbol.is_empty() {
            return base.child(text(symbol.clone()).font(scaled(self.theme.icon, size - palette.medium)).color(ink));
        }
        let unicode = &decoration.unicode;
        if !unicode.is_empty() {
            return base.child(text(unicode.clone()).font(scaled(self.theme.body, size * decoration.scale)).color(ink));
        }
        let request = Size::new(size.into(), size.into());
        if let Some(image) = self.pictures.get(&decoration.picture, request) {
            return base.pixels_fit(&image, SurfaceFit::Fit);
        }
        let initial = name.chars().next().unwrap_or('?').to_uppercase().to_string();
        base.radius(size / 2.)
            .fill(palette.fallback)
            .child(text(initial).font(scaled(self.theme.body, (size * 0.4).round())).color(palette.on_fallback))
    }

    fn cell(&self, group: Section, index: usize) -> El {
        let at = index as i32;
        let (entry, decoration) = self.shown.borrow_mut().read(self, index);
        let name = &entry.name;
        let subtitle = &entry.subtitle;
        let palette = &self.theme.tokens;
        let selected = self.selected == at;
        let (ink, secondary) = match (selected, self.target_index == at) {
            (true, _) => (palette.on_selected, palette.on_selected),
            (_, true) => (palette.on_fallback, palette.secondary),
            _ => (palette.ink, palette.secondary),
        };
        let icon = decoration.show_icon.then(|| self.icon(group.icon, &decoration, name, ink));
        let pin = entry.pinned.then(|| text("push_pin").font(self.theme.icon).color(ink));
        let size = palette.pin;
        let source = self
            .pictures
            .get(&decoration.source, Size::new(size.into(), size.into()))
            .map(|picture| row().size(size, size).pixels_fit(&picture, SurfaceFit::Fit));
        let mut cell = if group.grid {
            let height = self.label_baseline + if icon.is_some() { group.icon + palette.small } else { 0. };
            let title = label(name, &entry.marked_name, palette.faces.tile, ink);
            let inset = if group.bare { palette.small } else { self.padding };
            let content = col()
                .w_full()
                .h(height)
                .items_center()
                .gap(palette.small)
                .children(icon)
                .child(title.w_full().align(Align::Center).max_lines(2));
            let offset = Some(self.tile_gap);
            col()
                .size(group.width - self.tile_gap, group.pitch - self.tile_gap)
                .radius(palette.tile)
                .px(inset)
                .center()
                .child(content)
                .child(row().pin(None, offset, offset, None).gap(self.tile_gap).children(source).children(pin))
        } else {
            let top = if index == group.first { palette.outer } else { palette.inner };
            let bottom = if index + 1 == group.first + group.count { palette.outer } else { palette.inner };
            let title = label(name, &entry.marked_name, self.theme.body, ink).truncate();
            let caption = (!subtitle.is_empty() && decoration.description)
                .then(|| label(subtitle, &entry.marked_subtitle, palette.faces.caption, secondary).truncate());
            let lines = col().grow(1.).min_w(0.).gap(palette.line_gap).child(title).children(caption);
            let badge = &decoration.badge;
            let tag = (!badge.is_empty()).then(|| {
                row()
                    .center()
                    .px(palette.small)
                    .h(palette.pin + palette.small)
                    .radius(palette.pin)
                    .fill(palette.chip)
                    .child(text(badge.clone()).font(palette.faces.tile).color(secondary))
            });
            row()
                .w_full()
                .h(group.pitch - self.gap)
                .corners([top, top, bottom, bottom])
                .px(self.padding)
                .gap(self.padding)
                .items_center()
                .children(icon)
                .child(lines)
                .children(pin)
                .children(tag)
                .children(source)
        };
        let fill = match (selected, self.target_index == at, group.bare) {
            (_, true, _) => palette.fallback,
            (true, _, _) => palette.selected,
            (_, _, true) => Color::TRANSPARENT,
            _ => native::color(self.surface),
        };
        if !group.bare && !selected {
            cell = cell.border(palette.border, palette.outline);
        }
        let cell = cell
            .key(format!("result-{at}"))
            .fill(fill)
            .role("listitem")
            .label(name)
            .description(subtitle)
            .a11y_selected(selected)
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .hover(ink.alpha(palette.hover))
            .press(ink.alpha(palette.press))
            .on_pointer_move(|s: &mut Self, _| {
                if s.keyboard {
                    s.pointer_moved();
                }
            })
            .on_press(move |s: &mut Self| s.activated(at))
            .on_secondary_press(move |s: &mut Self, p: PointerPress, _| s.context_requested(at, p.x, p.y));
        if !group.grid || !self.can_drag || !entry.app {
            return cell;
        }
        let opacity = if self.lifted == at { self.drag_opacity } else { 1. };
        cell.opacity(opacity).on_drag(move |s: &mut Self, drag: &mut Drag, _| {
            let [x, y] = drag.window;
            match drag.phase {
                Phase::Down => s.grabbed(at, x, y),
                Phase::Move if s.lifted == at || drag.dx.hypot(drag.dy) >= 10. => {
                    if drag.touch() && s.lifted != at {
                        return s.released(true);
                    }
                    s.dragging(x, y);
                }
                Phase::Up => s.released(drag.cancelled()),
                _ => {}
            }
        })
    }

    fn line(&self, group: Section, line: usize) -> El {
        let start = group.first + line * group.columns;
        let end = (start + group.columns).min(group.first + group.count);
        let cells = (start..end).map(|index| self.cell(group, index));
        if group.grid {
            return row().w_full().h(group.pitch).padding(self.tile_gap / 2.).gap(self.tile_gap).children(cells);
        }
        col().w_full().h(group.pitch).children(cells)
    }

    fn render(&self, _: &mut Cx<Self>) -> El {
        self.shown.borrow_mut().refresh(&self.model, &self.decorate);
        let groups = self.sections.iter().copied().enumerate().map(|(i, group)| {
            let rows = col()
                .w_full()
                .no_scroll_anchor()
                .virtual_rows(
                    group.count.div_ceil(group.columns),
                    group.pitch,
                    move |_: &Self, line| format!("{i}-{line}").into(),
                    move |s: &Self, line| s.line(group, line),
                )
                .virtual_overscan(0.3, 0.1);
            col().w_full().pt(group.lead).child(rows)
        });
        col().key("results").w_full().h_full().scroll(ScrollSpec { stick_bottom: false }).children(groups)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_controllers_match_is_bold() {
        let name = "É<&> 'abc' abc";
        assert_eq!(marked(name, "É&lt;&amp;&gt; &#039;<b>abc</b>&#039; abc"), Some((7, 10)));
        assert_eq!(marked("a&b", "a<b>&amp;</b>b"), Some((1, 2)));
        assert_eq!(marked("<b>x</b>", "&lt;b&gt;x&lt;/b&gt;"), None);
        assert_eq!(marked("é", "<b>x</b>"), None);
    }
}
