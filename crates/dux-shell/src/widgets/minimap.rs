// Ported from dux-qt-runtime's textminimap.cpp (LGPL-3.0-only).
use super::*;
use dux_engine::coerce::number;
use dux_quick::{field, text_document::lines};
use dux_scene::{Cmd, Color, DisplayList, Paint, Rect, RectCmd};
use item::item::{HEIGHT, WIDTH};

class! {
    pub(super) MINIMAP "TextMinimap": item::ITEM, mod map {
        qt: "qs::widgets::TextMinimap";
        state: |_| Rc::new(Minimap);
        props {
            DOCUMENT "document": Ty::Object("TextDocument");
            COLOR "color": Ty::Color => Def::Color(1., 1., 1., 1.);
            LINE "lineHeight": Ty::Real => Def::Num(2.);
            CHAR "charWidth": Ty::Real => Def::Num(1.);
            TAB "tabWidth": Ty::Int => Def::Num(4.);
            Y "contentY": Ty::Real;
            CONTENT "contentHeight": Ty::Real;
            VIEW "viewportHeight": Ty::Real;
            GAP "documentY": Ty::Real;
            SLIDER "sliderY": Ty::Real, flag::READONLY;
            SIZE "sliderHeight": Ty::Real, flag::READONLY;
        }
        signals {
            SLIDER_CHANGED "sliderChanged";
        }
        methods {
            "contentYAt" => |o, a| Ok(mapping(o).at(number(a, 0)).into());
            "contentYForSlider" => |o, a| Ok(mapping(o).drag(number(a, 0)).into());
            "lineAt" => |o, a| Ok(line_at(o, number(a, 0)).into());
        }
    }
}
use map::*;

struct Minimap;
impl Native for Minimap {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Minimap)
    }
    fn filter(&self, _: &Obj, slot: Slot, v: Value) -> Option<Value> {
        if matches!(slot, LINE | CHAR | TAB) { Some(v.number().max(1.).into()) } else { Some(v) }
    }
    fn changed(&self, o: &Obj, slot: Slot, old: &Value) {
        if slot == DOCUMENT {
            if let Some(d) = old.as_object() {
                lines::unobserve(&d, o)
            }
            if let Some(d) = o.obj(DOCUMENT) {
                lines::observe(&d, o, |o, _| refresh(o))
            }
        }
        if matches!(slot, HEIGHT | WIDTH | DOCUMENT..=GAP) {
            refresh(o)
        }
    }
}

fn editor(o: &Obj) -> Option<Obj> {
    o.obj(DOCUMENT)?.parent().filter(|e| e.is_class(&dux_quick::text_edit::TEXT_EDIT))
}

struct Mapping {
    scale: f64,
    gap: f64,
    y: f64,
    view: f64,
    range: f64,
    top: f64,
    travel: f64,
}
impl Mapping {
    fn new(scale: f64, gap: f64, y: f64, view: f64, content: f64, height: f64) -> Self {
        // Padding stays at full size. A tall map scrolls just enough to
        // bring its last line into view at the end of the editor.
        let offset = gap * (1. - scale);
        let total = offset + content * scale;
        let range = (content - view).max(0.);
        let top = if range > 0. { y.clamp(0., range) / range * (total - height).max(0.) } else { 0. };
        let travel = total.min(height) - offset - view * scale;
        Self { scale, gap, y, view, range, top, travel }
    }
    fn slider(&self) -> f64 {
        self.gap + (self.y - self.gap) * self.scale - self.top
    }
    fn at(&self, y: f64) -> f64 {
        if self.scale <= 0. {
            return self.y;
        }
        ((y + self.top - self.gap) / self.scale + self.gap - self.view / 2.).clamp(0., self.range)
    }
    fn drag(&self, y: f64) -> f64 {
        if self.travel <= 0. {
            return 0.;
        }
        ((y - self.gap * (1. - self.scale)) / self.travel * self.range).clamp(0., self.range)
    }
    fn document_y(&self, y: f64) -> f64 {
        (y + self.top - self.gap) / self.scale
    }
}

fn mapping(o: &Obj) -> Mapping {
    let height = editor(o)
        .and_then(|e| field::page(&e))
        .and_then(|page| Some(page.rows.first()?.layout.lines().first()?.rect.h))
        .unwrap_or_default();
    let scale = if height > 0. { o.num(LINE) / height } else { 0. };
    Mapping::new(scale, o.num(GAP), o.num(Y), o.num(VIEW), o.num(CONTENT), o.num(HEIGHT))
}

fn refresh(o: &Obj) {
    let m = mapping(o);
    let y = m.slider();
    let h = m.scale * m.view;
    let (moved, resized) = (o.num(SLIDER) != y, o.num(SIZE) != h);
    item::update(o);
    if moved || resized {
        o.set_quiet(SLIDER, y);
        o.set_quiet(SIZE, h);
        if moved {
            o.announce(SLIDER)
        }
        if resized {
            o.announce(SIZE)
        }
        o.emit(SLIDER_CHANGED, &[]);
    }
}

fn line_at(o: &Obj, y: f64) -> i32 {
    let m = mapping(o);
    if m.scale <= 0. {
        return -1;
    }
    let Some(page) = editor(o).and_then(|e| field::page(&e)) else { return -1 };
    let at = m.document_y(y);
    let n = page.rows.partition_point(|r| r.at.y + r.layout.size().h <= at);
    if page.rows.get(n).is_some_and(|r| at >= r.at.y) { n as i32 } else { -1 }
}

impl item::Visual for Minimap {
    fn paint(&self, o: &Obj, list: &mut DisplayList) {
        let Some(e) = editor(o) else { return };
        let Some(page) = field::page(&e) else { return };
        let Some(d) = o.obj(DOCUMENT) else { return };
        let m = mapping(o);
        let (w, h) = (o.num(WIDTH), o.num(HEIGHT));
        if m.scale <= 0. || w <= 0. || h <= 0. {
            return;
        }
        let brush = Brush {
            tab: o.num(TAB).max(1.),
            cell: o.num(CHAR).max(1.),
            color: o.get(COLOR).as_color().unwrap_or(Color::WHITE),
            width: w,
        };
        let first = page.rows.partition_point(|r| r.at.y + r.layout.size().h <= m.document_y(0.));
        field::read(&e, |editor| {
            lines::with_runs(&d, |styles| {
                for (n, row) in page.rows.iter().enumerate().skip(first) {
                    let y = m.gap + row.at.y * m.scale - m.top;
                    if y >= h {
                        break;
                    }
                    let Some(text) = editor.text().get(row.start..row.start + row.len) else { continue };
                    let runs = styles.runs(n);
                    let lines = row.layout.lines();
                    let start = lines.partition_point(|l| y + l.rect.bottom() * m.scale <= 0.);
                    for line in &lines[start..] {
                        let top = (y + line.rect.y * m.scale).round();
                        if top >= h {
                            break;
                        }
                        let height = (line.rect.h * m.scale).round();
                        let ink = (height - (height / 3.).floor().max(1.)).max(1.);
                        let bottom = (top + ink).min(h);
                        let top = top.max(0.);
                        if bottom <= top {
                            continue;
                        }
                        let Some(chars) = text.get(line.range.clone()) else { continue };
                        brush.paint(list, chars, line.range.start, runs, top, bottom - top);
                    }
                }
            })
        });
    }
}

struct Brush {
    tab: f64,
    cell: f64,
    color: Color,
    width: f64,
}
impl Brush {
    // A surrogate pair occupies one cell. Format offsets are still byte
    // offsets into the whole paragraph, even on a wrapped line.
    fn paint(&self, list: &mut DisplayList, chars: &str, start: usize, runs: &[lines::Run], top: f64, height: f64) {
        let Self { tab, cell, color, width: w } = *self;
        let mut column = 0.;
        let mut run = runs.partition_point(|r| r.range.end <= start);
        let mut last = None;
        for (i, c) in chars.char_indices() {
            let x = column * cell;
            if x >= w {
                break;
            }
            column = if c == '\t' { ((column / tab).floor() + 1.) * tab } else { column + 1. };
            if c.is_whitespace() {
                last = None;
                continue;
            }
            let at = start + i;
            while run < runs.len() && runs[run].range.end <= at {
                run += 1
            }
            let ink = runs.get(run).filter(|r| r.range.start <= at).and_then(|r| r.style.color).unwrap_or(color);
            let right = (x + cell).min(w);
            if last == Some(ink)
                && let Some(Cmd::Rect(rect)) = list.cmds.last_mut()
            {
                rect.rect.w = right - rect.rect.x;
            } else {
                let rect = Rect::new(x, top, right - x, height);
                list.cmds.push(Cmd::from(RectCmd {
                    rect,
                    radii: [0.; 4],
                    fill: Paint::Solid(ink),
                    border: 0.,
                    border_color: ink,
                    antialias: false,
                }));
            }
            last = Some(ink);
        }
    }
}

#[test]
fn map_cells_follow_scalars_tabs_and_format_colors() {
    let brush = Brush { tab: 4., cell: 1., color: Color::WHITE, width: 6. };
    let mut list = DisplayList::default();
    let style = lines::Style { color: Some(Color::BLACK), ..Default::default() };
    brush.paint(&mut list, "😀😀\tabc", 0, &[lines::Run { range: 9..12, style }], 0., 1.);
    let [Cmd::Rect(first), Cmd::Rect(last)] = list.cmds.as_slice() else { panic!("expected two runs") };
    assert_eq!(first.rect, Rect::new(0., 0., 2., 1.));
    assert_eq!(last.rect, Rect::new(4., 0., 2., 1.));
    assert!(matches!(last.fill,Paint::Solid(c) if c==Color::BLACK));
}

#[test]
fn slider_round_trips_with_unscaled_padding() {
    for height in [100., 1000.] {
        for y in [0., 250., 1580.] {
            let map = Mapping::new(0.125, 12., y, 420., 2000., height);
            assert!((map.drag(map.slider()) - y).abs() < 1e-8);
            assert!((map.at(map.slider() + 420. * 0.125 / 2.) - y).abs() < 1e-8);
        }
    }
}
