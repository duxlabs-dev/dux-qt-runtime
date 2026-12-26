//! Parts shared by the two styles. Geometry is logical, including a half-pixel
//! centre on odd-sized handles. Only Fusion snaps handles along the groove.
use crate::{
    Style, Styled,
    buttons::*,
    combo::{COMBO, cb},
    control::{self, FRAME, PANE, TOOL_BAR, basic, c},
    fusion,
    material::{self, m, rgb},
    popup::{self, MENU_ITEM, SEPARATOR, TIP},
    ranges::*,
    scroll::{BAR, bar},
    style::{self, delegate},
};
use dux_engine::{
    Native, Obj, Slot, Value, class,
    color::{darker, lighter},
};
use dux_quick::{
    host,
    item::{self, ITEM, Visual, item as i},
};
use dux_scene::{
    Cap, Cmd, Color, DisplayList, Join, Paint, Path, PathCmd, PathEl, Point, Rect, RectCmd, ShadowCmd, Stops, Stroke,
    TextCmd, TextRequest,
};
use std::rc::Rc;

class! { PART "StyleIndicator":ITEM,mod part {} }
fn add(o: &Obj, target: &Obj, slot: Slot, w: f64, h: f64) {
    if target.obj(slot).is_some() || target.binding(slot).is_some() {
        return;
    }
    let p = crate::child(o, &PART);
    item::set_visual(&p, &Mark);
    if mat(o) && o.is_class(&SWITCH) {
        item::set_size(&p, w, h);
    } else if !mat(o) && o.is_class(&COMBO) {
        item::set_implicit_size(&p, 10., h);
        item::set_size(&p, w, h);
    } else {
        item::set_implicit_size(&p, w, h);
    }
    target.set(slot, p);
}
fn mat(o: &Obj) -> bool {
    style::of(o) == Style::Material
}
/// One of the two of a range slider.
pub(crate) fn make_handle(o: &Obj, n: &Obj) {
    add(o, n, node::HANDLE, 13., 13.)
}
pub(crate) fn install(o: &Obj) {
    let material = mat(o);
    if crate::parts::checkable(o) {
        let (w, h) = match (o.is_class(&SWITCH), material) {
            (true, true) => (52., 32.),
            (true, false) => (40., 16.),
            (false, true) if o.is_class(&CHECK) => (18., 18.),
            (false, true) => (20., 20.),
            _ => (14., 14.),
        };
        add(o, o, b::INDICATOR, w, h);
    } else if o.is_class(&SLIDER) && !o.is_class(&DIAL) {
        add(o, o, slider::HANDLE, 13., 13.);
    } else if o.is_class(&RANGE) {
        for s in [range::FIRST, range::SECOND] {
            let n = o.group(s).unwrap();
            make_handle(o, &n);
            if let Some(p) = n.obj(node::HANDLE) {
                item::set_parent_item(&p, Some(o));
                n.set(node::HANDLE_W, p.num(i::IMPLICIT_WIDTH));
                n.set(node::HANDLE_H, p.num(i::IMPLICIT_HEIGHT));
            }
            let weak = o.downgrade();
            n.on(item::changed(node::VISUAL), move |_, _| {
                if let Some(o) = weak.upgrade() {
                    place(&o)
                }
            });
        }
    } else if o.is_class(&COMBO) {
        let (w, h) = if material { (40., 24.) } else { (20., 6.) };
        add(o, o, cb::INDICATOR, w, h);
    }
}
impl Native for Styled {
    fn complete(&self, o: &Obj) {
        if self.0 == Style::Basic {
            return;
        }
        if !mat(o) {
            let palette = o.obj(i::PALETTE).unwrap();
            for s in 0..palette.ty().props.len() {
                let weak = o.downgrade();
                palette.on(item::changed(s), move |_, _| {
                    if let Some(o) = weak.upgrade() {
                        place(&o);
                        item::update(&o)
                    }
                });
            }
        }
        control::refresh(o);
        place(o);
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if self.0 == Style::Basic || !o.is_complete() {
            return;
        }
        if o.is_class(&SLIDER) && s == slider::VERTICAL || o.is_class(&RANGE) && s == range::VERTICAL {
            control::refresh(o);
        }
        if matches!(s, i::WIDTH | i::HEIGHT | i::ENABLED | i::ACTIVE_FOCUS) || s >= c::FONT {
            place(o);
            item::update(o);
        }
    }
}
fn place(o: &Obj) {
    let move_part = |p: Option<Obj>, x: f64, y: f64| {
        if let Some(p) = p
            && p.is_class(&PART)
        {
            item::set_position(&p, Point::new(x, y));
            item::update(&p);
        }
    };
    let (w, h) = (o.num(i::WIDTH), o.num(i::HEIGHT));
    if crate::parts::checkable(o) || o.is_class(&COMBO) {
        let combo = o.is_class(&COMBO);
        let Some(p) = o.obj(if combo { cb::INDICATOR } else { b::INDICATOR }) else { return };
        let right = (combo || delegate(o)) != o.flag(c::MIRRORED);
        let x = if combo {
            if right { w - p.num(i::WIDTH) } else { 0. }
        } else if crate::parts::is_alone(o) {
            (w - p.num(i::WIDTH)) / 2.
        } else if right {
            w - o.num(c::RIGHT) - p.num(i::WIDTH)
        } else {
            o.num(c::LEFT)
        };
        let y = (h - p.num(i::HEIGHT)) / 2.;
        move_part(Some(p), x, y);
    } else if o.is_class(&SLIDER) || o.is_class(&RANGE) {
        let pair = o.is_class(&RANGE);
        let vert = o.flag(if pair { range::VERTICAL } else { slider::VERTICAL });
        let handle = |p: Option<Obj>, pos: f64| {
            let d = pos * (o.num(if vert { c::AVAILABLE_H } else { c::AVAILABLE_W }) - 13.);
            let d = if mat(o) { d } else { d.round() };
            let (x, y) = if vert { ((w - 13.) / 2., o.num(c::TOP) + d) } else { (o.num(c::LEFT) + d, (h - 13.) / 2.) };
            move_part(p, x, y)
        };
        if pair {
            for s in [range::FIRST, range::SECOND] {
                let n = o.group(s).unwrap();
                handle(n.obj(node::HANDLE), n.num(node::VISUAL))
            }
        } else {
            handle(o.obj(slider::HANDLE), o.num(value::VISUAL))
        }
    }
}

fn alpha(color: Color, a: f32) -> Color {
    Color { a, ..color }
}
fn line(l: &mut DisplayList, points: &[(f64, f64)], width: f64, color: Color) {
    let mut path = Path::default();
    for &(x, y) in points {
        let p = Point::new(x, y);
        path.0.push(if path.0.is_empty() { PathEl::Move(p) } else { PathEl::Line(p) });
    }
    let stroke = Stroke { width, cap: Cap::Round, join: Join::Round, miter_limit: 2., dash: vec![], dash_offset: 0. };
    l.cmds.push(Cmd::from(PathCmd {
        path: Rc::new(path),
        fill: None,
        stroke: Some((Paint::Solid(color), stroke)),
        antialias: true,
    }));
}
fn arrow(l: &mut DisplayList, x: f64, y: f64, direction: f64, width: f64, color: Color) {
    let half = width / 2.;
    let dy = direction * half / 2.;
    let path = Path(vec![
        PathEl::Move(Point::new(x - half, y - dy)),
        PathEl::Line(Point::new(x + half, y - dy)),
        PathEl::Line(Point::new(x, y + dy)),
        PathEl::Close,
    ]);
    l.cmds.push(Cmd::from(PathCmd {
        path: Rc::new(path),
        fill: Some((Paint::Solid(color), Default::default())),
        stroke: None,
        antialias: true,
    }));
}
pub(crate) fn panel(l: &mut DisplayList, rect: Rect, r: f64, fill: Paint, border: f64, edge: Color) {
    if rect.is_empty() {
        return;
    }
    l.cmds.push(Cmd::from(RectCmd { rect, radii: [r; 4], fill, border, border_color: edge, antialias: r > 0. }))
}
pub(crate) fn solid(l: &mut DisplayList, rect: Rect, r: f64, color: Color) {
    panel(l, rect, r, Paint::Solid(color), 0., Color::TRANSPARENT)
}
fn gradient(r: Rect, top: Color, bottom: Color) -> Paint {
    Paint::Linear {
        from: Point::new(r.x, r.y),
        to: Point::new(r.x, r.bottom()),
        spread: Default::default(),
        stops: Stops(vec![(0., top), (1., bottom)]),
    }
}
pub(crate) fn palette(o: &Obj, name: &str) -> Color {
    let p = o.obj(i::PALETTE);
    fusion::palette(p.as_ref(), name)
}
fn accent(o: &Obj) -> Color {
    if mat(o) { material::color(o, m::ACCENT) } else { palette(o, "highlight") }
}
fn ink(o: &Obj) -> Color {
    if mat(o) {
        material::color(o, if o.flag(i::ENABLED) { m::FOREGROUND } else { m::HINT_TEXT_COLOR })
    } else if o.flag(i::ENABLED) {
        palette(o, "text")
    } else {
        rgb(0xbebebe)
    }
}
fn label(o: &Obj, l: &mut DisplayList, text: Rc<str>, rect: Rect, center: bool, color: Color) {
    let Some(engine) = host::text(o.engine()) else { return };
    if text.is_empty() || rect.is_empty() {
        return;
    }
    let font = o.get(c::FONT).as_font().unwrap_or_default();
    let mut request = TextRequest::new(text, (*font).clone());
    let layout = engine.layout(&request);
    let sz = layout.size();
    let layout = if sz.w > rect.w {
        request.width = Some(rect.w);
        request.elide = dux_scene::Elide::Right;
        engine.layout(&request)
    } else {
        layout
    };
    let dx = if center {
        0.5
    } else if o.flag(c::MIRRORED) {
        1.
    } else {
        0.
    };
    let origin = Point::new(rect.x + (rect.w - sz.w).max(0.) * dx, rect.y + ((rect.h - sz.h) / 2.).floor());
    l.cmds.push(Cmd::from(TextCmd {
        layout,
        origin,
        color,
        style: Default::default(),
        render: Default::default(),
        selection: None,
    }))
}

struct Mark;
impl Visual for Mark {
    fn paint(&self, p: &Obj, l: &mut DisplayList) {
        let Some(o) = item::parent_item(p) else { return };
        let r = item::local_rect(p);
        let material = mat(&o);
        let theme = |s| material::color(&o, s);
        let enabled = o.flag(i::ENABLED);
        let accent = accent(&o);
        if o.is_class(&COMBO) {
            let (x, y) = (r.w / 2., r.h / 2.);
            if material {
                arrow(l, x, y + 0.5, 1., 10., ink(&o));
            } else {
                arrow(l, x, y, 1., 8., alpha(ink(&o), 0.75));
            }
        } else if !crate::parts::checkable(&o) {
            if material {
                let pressed = o.is_class(&SLIDER) && o.flag(slider::PRESSED);
                if pressed || o.flag(c::HOVERED) {
                    solid(l, r.inflate(12.), 20., alpha(accent, 0.12))
                }
                solid(l, r, 7., if enabled { accent } else { theme(m::SLIDER_DISABLED_COLOR) })
            } else {
                panel(l, r, 2., gradient(r, Color::WHITE, rgb(0xeeeeee)), 1., rgb(0xababab))
            }
        } else {
            let on = o.flag(b::CHECKED);
            let edge = if material {
                if !enabled {
                    theme(m::ICON_DISABLED_COLOR)
                } else if on {
                    accent
                } else {
                    theme(m::SECONDARY_TEXT_COLOR)
                }
            } else {
                rgb(0xbcbcbc)
            };
            if o.is_class(&SWITCH) {
                let right = on != o.flag(c::MIRRORED);
                if material {
                    let track = theme(match (enabled, on) {
                        (true, true) => m::SWITCH_CHECKED_TRACK_COLOR,
                        (true, false) => m::SWITCH_UNCHECKED_TRACK_COLOR,
                        (false, true) => m::SWITCH_DISABLED_CHECKED_TRACK_COLOR,
                        (false, false) => m::SWITCH_DISABLED_UNCHECKED_TRACK_COLOR,
                    });
                    let thumb = theme(match (enabled, on) {
                        (true, true) => m::SWITCH_CHECKED_HANDLE_COLOR,
                        (true, false) => m::SWITCH_UNCHECKED_HANDLE_COLOR,
                        (false, true) => m::SWITCH_DISABLED_CHECKED_HANDLE_COLOR,
                        (false, false) => m::SWITCH_DISABLED_UNCHECKED_HANDLE_COLOR,
                    });
                    panel(l, r, 16., Paint::Solid(track), if on { 0. } else { 2. }, thumb);
                    let d = if o.flag(b::DOWN) {
                        28.
                    } else if on {
                        24.
                    } else {
                        16.
                    };
                    solid(l, Rect::new(if right { 36. } else { 16. } - d / 2., 16. - d / 2., d, d), d / 2., thumb)
                } else {
                    let track = if on { fusion::merge(accent, palette(&o, "button"), 56) } else { rgb(0xd0d0d0) };
                    let edge = if on { darker(accent, 1.38) } else { rgb(0xababab) };
                    panel(l, r, 2., gradient(r, darker(track, 1.10), lighter(track, 1.1)), 1., edge);
                    let thumb = Rect::new(if right { 20. } else { 0. }, 0., 20., 16.);
                    panel(l, thumb, 1., gradient(thumb, Color::WHITE, rgb(0xededed)), 1., rgb(0xababab))
                }
            } else if o.is_class(&RADIO) {
                panel(
                    l,
                    r,
                    r.w / 2.,
                    Paint::Solid(if material { Color::TRANSPARENT } else { Color::WHITE }),
                    if material { 2. } else { 1. },
                    if material { edge } else { rgb(0x999999) },
                );
                if on {
                    solid(
                        l,
                        r.inflate(if material { -5. } else { -3. }),
                        6.,
                        if material { edge } else { rgb(0x444444) },
                    )
                }
            } else {
                let partial = o.num(check::STATE) == 1.;
                let fill = if !material {
                    Color::WHITE
                } else if on || partial {
                    edge
                } else {
                    Color::TRANSPARENT
                };
                panel(l, r, if material { 2. } else { 0. }, Paint::Solid(fill), if material { 2. } else { 1. }, edge);
                let check = if material { theme(m::PRIMARY_HIGHLIGHTED_TEXT_COLOR) } else { rgb(0x333333) };
                if partial {
                    solid(l, Rect::new(4., r.h / 2. - 1., r.w - 8., 2.), 0., check)
                } else if on {
                    let pts =
                        if material { [(3., 9.), (7., 13.), (15., 5.)] } else { [(5., 7.), (7., 10.), (10., 3.5)] };
                    line(l, &pts, if material { 2.2 } else { 1.7 }, check)
                }
            }
        }
    }
}

fn groove(o: &Obj, l: &mut DisplayList, r: Rect) {
    if !basic(o, c::BACKGROUND) {
        return;
    }
    let material = mat(o);
    let primary = accent(o);
    let pair = o.is_class(&RANGE);
    let vertical = o.flag(if pair { range::VERTICAL } else { slider::VERTICAL });
    let (a, b) = if pair {
        (o.group(range::FIRST).unwrap().num(node::VISUAL), o.group(range::SECOND).unwrap().num(node::VISUAL))
    } else {
        (if vertical || o.flag(c::MIRRORED) { 1. } else { 0. }, o.num(value::VISUAL))
    };
    let side = if material { 4. } else { 5. };
    let length = if vertical { r.h } else { r.w };
    let inset = if material { 12.5 } else { 0. };
    let pos = |n: f64| if material { inset + n * (length - inset * 2.) } else { 6.5 + n * (length - 13.) };
    let groove = |start: f64, end: f64| {
        if vertical {
            Rect::new((r.w - side) / 2., start, side, end - start)
        } else {
            Rect::new(start, (r.h - side) / 2., end - start, side)
        }
    };
    let whole = groove(inset, length - inset);
    let start = if !pair && a == 0. { inset } else { pos(a) };
    let end = if !pair && a == 1. { length - inset } else { pos(b) };
    let (start, end) = if !pair && a == 1. { (pos(b), end) } else { (start.min(end), start.max(end)) };
    let active = groove(start, end);
    if material {
        solid(l, whole, 2., alpha(primary, 0.3));
        if o.flag(i::ENABLED) {
            solid(l, active, 2., primary)
        }
    } else {
        panel(l, whole, 2., gradient(whole, rgb(0xc9c9c9), rgb(0xe4e4e4)), 1., rgb(0xababab));
        panel(l, active, 2., gradient(active, primary, lighter(primary, 1.2)), 1., darker(primary, 1.38))
    }
}

fn raised(l: &mut DisplayList, r: Rect, radius: f64, blur: f64) {
    l.cmds.push(Cmd::from(ShadowCmd {
        rect: r,
        radii: [radius; 4],
        color: alpha(Color::BLACK, 0.23),
        offset: Point::new(0., blur / 4.),
        blur,
        spread: 0.,
    }))
}
fn button(o: &Obj, l: &mut DisplayList, r: Rect) {
    let material = mat(o);
    let checked = o.flag(b::CHECKED);
    let down = o.flag(b::DOWN);
    let hover = o.flag(c::HOVERED);
    let primary = accent(o);
    let mut color = ink(o);
    let row = delegate(o);
    let tab = o.is_class(&TAB);
    if basic(o, c::BACKGROUND) {
        if row {
            let selected = o.get_named("highlighted").is_some_and(|v| v.truthy());
            if material {
                if selected || hover || down {
                    solid(l, r, 0., material::color(o, m::LIST_HIGHLIGHT_COLOR))
                }
            } else if selected || hover || down {
                solid(l, r, 0., primary);
                color = palette(o, "highlightedText")
            } else if !o.is_class(&MENU_ITEM) {
                solid(l, r, 0., palette(o, "base"))
            }
        } else if !crate::parts::checkable(o) {
            let round = o.is_class(&ROUND);
            let flat = o.is_class(&TOOL) || o.is_class(&BUTTON) && o.flag(button::FLAT);
            let highlight = o.is_class(&BUTTON) && o.flag(button::HIGHLIGHTED);
            if material && (checked || highlight) {
                color = primary
            }
            if material && tab {
                if down || hover {
                    solid(l, r, 0., alpha(primary, 0.09))
                }
            } else if !(flat && !down && !hover && !checked) {
                let mut face = item::geometry(&o.obj(c::BACKGROUND).unwrap());
                let radius = if round {
                    if o.num(round::RADIUS) > 0. { o.num(round::RADIUS) } else { face.h / 2. }
                } else if material {
                    20.
                } else {
                    2.
                };
                if material {
                    if !flat {
                        raised(l, face, radius, if round || down { 12. } else { 4. })
                    }
                    let fill = if flat {
                        alpha(primary, 0.10)
                    } else if highlight {
                        color = Color::WHITE;
                        primary
                    } else if material::is_dark(o) {
                        alpha(rgb(0xcccccc), 0.25)
                    } else {
                        rgb(0xd6d7d7)
                    };
                    solid(l, face, radius, fill);
                } else {
                    if tab && !checked {
                        face = Rect::new(0., 2., r.w, r.h - 2.)
                    }
                    let base = fusion::button(o.obj(i::PALETTE).as_ref(), highlight, down || checked, hover);
                    let fill = if tab {
                        let tab_color = palette(o, "button");
                        if checked {
                            gradient(face, lighter(tab_color, 1.05), tab_color)
                        } else {
                            Paint::Solid(darker(tab_color, 1.075))
                        }
                    } else if down || checked {
                        Paint::Solid(base)
                    } else {
                        gradient(face, lighter(base, 1.24), lighter(base, 1.02))
                    };
                    let edge = if tab {
                        rgb(0xbcbcbc)
                    } else if highlight {
                        darker(primary, 1.25)
                    } else {
                        rgb(0xababab)
                    };
                    panel(l, face, if tab { 0. } else { radius }, fill, 1., edge)
                }
                if o.is_class(&DELAY) {
                    solid(l, Rect::new(face.x, face.bottom() - 3., face.w * o.num(delay::PROGRESS), 3.), 1., primary)
                }
            }
        }
    }
    if basic(o, c::CONTENT) && o.num(b::DISPLAY) != 0. {
        let mut area = item::geometry(&o.obj(c::CONTENT).unwrap());
        if let Some(p) = o.obj(b::INDICATOR) {
            let inset = p.num(i::WIDTH) + o.num(c::SPACING);
            if row == o.flag(c::MIRRORED) {
                area.x += inset
            }
            area.w -= inset;
        }
        label(o, l, o.string(b::TEXT), area, !crate::parts::checkable(o) && !row, color)
    }
}
fn field(o: &Obj, l: &mut DisplayList, r: Rect) {
    let material = mat(o);
    let spin = is_spin(o);
    let color = ink(o);
    let (w, h) = (r.w, r.h);
    if basic(o, c::BACKGROUND) {
        let focused = o.flag(i::ACTIVE_FOCUS);
        let edge = if focused {
            accent(o)
        } else if material {
            material::color(o, m::FRAME_COLOR)
        } else {
            rgb(0xababab)
        };
        if material {
            panel(l, r, 4., Paint::Solid(Color::TRANSPARENT), if focused { 2. } else { 1. }, edge);
        } else {
            let paint = if spin || o.flag(cb::EDITABLE) {
                Paint::Solid(Color::WHITE)
            } else if o.flag(cb::DOWN) {
                Paint::Solid(rgb(0xd3d3d3))
            } else {
                gradient(r, Color::WHITE, rgb(0xededed))
            };
            panel(l, r, 2., paint, 1., edge)
        }
    }
    if spin {
        if material {
            for x in [28., w - 28.] {
                solid(l, Rect::new(x - 9., h / 2. - 1., 18., 2.), 0., color)
            }
            solid(l, Rect::new(if o.flag(c::MIRRORED) { 27. } else { w - 29. }, h / 2. - 9., 2., 18.), 0., color)
        } else {
            let x = if o.flag(c::MIRRORED) { 9. } else { w - 9. };
            let strip = Rect::new(x - 8., 1., 16., h - 2.);
            panel(l, strip, 0., gradient(strip, Color::WHITE, rgb(0xededed)), 0., Color::TRANSPARENT);
            solid(l, Rect::new(strip.x - 1., strip.y, 1., strip.h), 0., rgb(0xbcbcbc));
            arrow(l, x, h * 0.25 + 1., -1., 8., alpha(color, 0.75));
            arrow(l, x, h * 0.75 - 1., 1., 8., alpha(color, 0.75));
        }
    }
    if basic(o, c::CONTENT) {
        let mut area = item::geometry(&o.obj(c::CONTENT).unwrap());
        if !spin {
            let padding = if material { 16. } else { 4. };
            area.x += padding;
            area.w -= padding;
        }
        label(o, l, o.string(if spin { spin::DISPLAY } else { cb::DISPLAY }), area, spin, color)
    }
}
/// As visible as it is now: it goes when nobody uses it.
pub(crate) fn scroll_bar(o: &Obj, l: &mut DisplayList) {
    let (material, r) = (mat(o), item::local_rect(o));
    let theme = |s| material::color(o, s);
    let shown = crate::scroll::fade(o).level();
    let is_indicator = o.is_class(&crate::scroll::INDICATOR);
    if shown == 0. || is_indicator && o.num(bar::SIZE) >= 1. {
        return;
    }
    if material && basic(o, c::BACKGROUND) {
        solid(l, r, 0., alpha(Color::BLACK, (14. / 255. * shown) as f32))
    }
    if basic(o, c::CONTENT) {
        let rect = item::geometry(&o.obj(c::CONTENT).unwrap());
        let color = if material {
            theme(if o.flag(bar::PRESSED) {
                m::SCROLL_BAR_PRESSED_COLOR
            } else if o.flag(c::HOVERED) {
                m::SCROLL_BAR_HOVERED_COLOR
            } else {
                m::SCROLL_BAR_COLOR
            })
        } else {
            palette(o, if o.flag(bar::PRESSED) { "dark" } else { "mid" })
        };
        let round = if material || is_indicator { 0. } else { rect.w.min(rect.h) / 2. };
        solid(l, rect, round, alpha(color, color.a * shown as f32))
    }
}
pub(crate) fn paint(o: &Obj, l: &mut DisplayList) {
    let r = item::local_rect(o);
    if r.is_empty() {
        return;
    }
    let material = mat(o);
    let theme = |s| material::color(o, s);
    if o.is_class(&ABSTRACT) {
        button(o, l, r)
    } else if o.is_class(&SLIDER) || o.is_class(&RANGE) {
        groove(o, l, r)
    } else if is_spin(o) || o.is_class(&COMBO) {
        field(o, l, r)
    } else if o.is_class(&BAR) {
        scroll_bar(o, l)
    } else if o.is_class(&SEPARATOR) && basic(o, c::CONTENT) {
        solid(
            l,
            item::geometry(&o.obj(c::CONTENT).unwrap()),
            0.,
            if material { theme(m::DIVIDER_COLOR) } else { rgb(0xbcbcbc) },
        )
    } else if o.is_class(&PANE) {
        if basic(o, c::BACKGROUND) {
            if o.is_class(&FRAME) {
                let box_rect = item::geometry(&o.obj(c::BACKGROUND).unwrap());
                panel(
                    l,
                    box_rect,
                    if material { 4. } else { 1. },
                    Paint::Solid(Color::TRANSPARENT),
                    1.,
                    if material { theme(m::FRAME_COLOR) } else { rgb(0xb7b7b7) },
                );
            } else if o.is_class(&TOOL_BAR) {
                if material {
                    solid(l, r, 0., theme(m::TOOL_BAR_COLOR))
                } else {
                    panel(l, r, 0., gradient(r, rgb(0xfafafa), rgb(0xeeeeee)), 0., Color::TRANSPARENT);
                    solid(l, Rect::new(0., r.h - 1., r.w, 1.), 0., rgb(0xababab))
                }
            } else if o.is_class(&popup::POPUP) {
                if material {
                    let radius = if o.is_class(&popup::DIALOG) { 28. } else { 4. };
                    raised(l, r, radius, 10.);
                    solid(l, r, radius, theme(if o.is_class(&TIP) { m::TOOLTIP_COLOR } else { m::DIALOG_COLOR }));
                } else {
                    let within = if o.is_class(&popup::MENU) || o.is_class(&TIP) { "base" } else { "window" };
                    panel(l, r, 2., Paint::Solid(palette(o, within)), 1., rgb(0xababab))
                }
            } else if !o.is_class(&crate::navigation::CONTAINER) && !o.is_class(&crate::scroll::VIEW) {
                solid(l, r, 0., if material { theme(m::BACKGROUND) } else { palette(o, "window") })
            }
        }
        if o.is_class(&TIP) && basic(o, c::CONTENT) {
            label(o, l, o.string(popup::tip::TEXT), r, true, if material { Color::WHITE } else { ink(o) })
        }
    }
}

/// An entry of a list: its background shows only what is done with it.
pub(crate) fn basic_row(o: &Obj, l: &mut DisplayList) {
    let (down, highlighted) = (o.flag(b::DOWN), o.flag(delegate::HIGHLIGHT));
    if control::basic(o, c::BACKGROUND) && (down || highlighted || o.flag(c::VISUAL_FOCUS)) {
        solid(l, item::local_rect(o), 0., palette(o, if down { "midlight" } else { "alternateBase" }))
    }
    if control::basic(o, c::CONTENT) {
        let room = Rect::new(o.num(c::LEFT), o.num(c::TOP), o.num(c::AVAILABLE_W), o.num(c::AVAILABLE_H));
        label(o, l, o.string(b::TEXT), room, false, palette(o, "text"))
    }
}

pub(crate) fn basic_menu(o: &Obj, l: &mut DisplayList) -> bool {
    if o.is_class(&popup::MENU) {
        if basic(o, c::BACKGROUND) {
            panel(l, item::local_rect(o), 0., Paint::Solid(palette(o, "base")), 1., palette(o, "mid"));
        }
    } else if o.is_class(&SEPARATOR) {
        if let Some(p) = o.obj(c::CONTENT).filter(|_| basic(o, c::CONTENT)) {
            solid(l, item::geometry(&p), 0., palette(o, "mid"));
        }
    } else if o.is_class(&MENU_ITEM) {
        let r = item::local_rect(o);
        let selected = o.flag(popup::menu_item::HIGHLIGHT) || o.flag(c::HOVERED) || o.flag(b::DOWN);
        if selected && basic(o, c::BACKGROUND) {
            solid(l, r, 0., palette(o, "highlight"));
        }
        let color = palette(o, if selected { "highlightedText" } else { "text" });
        let mut inset = 0.;
        if let Some(part) = o.obj(b::INDICATOR) {
            let check = o.flag(b::CHECKABLE);
            if check {
                inset = part.num(i::WIDTH) + o.num(c::SPACING);
            }
            if check && o.flag(b::CHECKED) && basic(o, b::INDICATOR) {
                let x = part.num(i::X) + part.num(i::WIDTH) / 2.;
                let y = r.h / 2.;
                line(l, &[(x - 6., y), (x - 2., y + 4.), (x + 6., y - 5.)], 2., color);
            }
        }
        if basic(o, c::CONTENT) {
            let x = o.num(c::LEFT) + if o.flag(c::MIRRORED) { 0. } else { inset };
            label(o, l, o.string(b::TEXT), Rect::new(x, 0., o.num(c::AVAILABLE_W) - inset, r.h), false, color);
        }
    } else {
        return false;
    }
    true
}
