//! The title bar and edges of a window whose compositor draws none.

use std::rc::Rc;

use dux_scene::{
    Affine, Cap, Cmd, Color, DisplayList, Elide, FontSpec, Frame, HAlign, Insets, Join, Paint, Path, PathCmd, PathEl,
    Point, Rect, RectCmd, Size, Stroke, TextCmd, TextEngine, TextRender, TextRequest, TextStyleEffect, WindowState,
};

const BAR: f64 = 30.0;
const EDGE: f64 = 4.0;
/// Where an edge's grip turns into its corner's.
const CORNER: f64 = 16.0;
const BUTTON: f64 = 36.0;

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Part {
    Content,
    Bar,
    /// `Qt.Edges` bits.
    Edge(u32),
    Minimize,
    Maximize,
    Close,
}

pub(crate) struct Look<'a> {
    pub title: &'a str,
    pub state: WindowState,
    pub active: bool,
    pub dark: bool,
    pub hover: Option<Part>,
}

/// What the frame takes from the window on each side.
pub(crate) fn insets(state: WindowState) -> Insets {
    match state {
        WindowState::Fullscreen => Insets::default(),
        WindowState::Maximized => Insets { top: BAR, ..Insets::default() },
        _ => Insets { left: EDGE, top: BAR, right: EDGE, bottom: EDGE },
    }
}

/// `at` and `outer` are the whole window's, frame included.
pub(crate) fn part(at: Point, outer: Size, state: WindowState) -> Part {
    if state == WindowState::Fullscreen {
        return Part::Content;
    }
    if state != WindowState::Maximized {
        let near = |v: f64, len: f64, grip: f64, low: u32, high: u32| match v {
            v if v < grip => low,
            v if v >= len - grip => high,
            _ => 0,
        };
        let (x, y) = (near(at.x, outer.w, EDGE, 2, 4), near(at.y, outer.h, EDGE, 1, 8));
        if x | y != 0 {
            let (cx, cy) = (near(at.x, outer.w, CORNER, 2, 4), near(at.y, outer.h, CORNER, 1, 8));
            return Part::Edge(if cx != 0 && cy != 0 { cx | cy } else { x | y });
        }
    }
    if at.y >= BAR {
        return Part::Content;
    }
    match ((outer.w - insets(state).right - at.x) / BUTTON) as i64 {
        0 => Part::Close,
        1 => Part::Maximize,
        2 => Part::Minimize,
        _ => Part::Bar,
    }
}

/// `inner` with the frame around it.
pub(crate) fn draw(inner: &Frame, look: &Look, text: &dyn TextEngine) -> Frame {
    let i = insets(look.state);
    let outer = Size::new(inner.size.w + i.left + i.right, inner.size.h + i.top + i.bottom);
    let grey = |v: u8| Color::from_u8(v, v, v, 255);
    let (back, ink) = match (look.dark, look.active) {
        (true, true) => (grey(0x30), grey(0xf0)),
        (true, false) => (grey(0x28), grey(0x90)),
        (false, true) => (grey(0xe4), grey(0x20)),
        (false, false) => (grey(0xf0), grey(0x80)),
    };
    let fill = |x, y, w, h, color| {
        Cmd::from(RectCmd {
            rect: Rect::new(x, y, w, h),
            radii: [0.0; 4],
            fill: Paint::Solid(color),
            border: 0.0,
            border_color: Color::TRANSPARENT,
            antialias: false,
        })
    };
    let mut cmds = vec![
        fill(i.left, i.top, inner.size.w, inner.size.h, inner.clear),
        Cmd::Save { transform: Affine::translate(i.left, i.top), opacity: 1.0 },
        Cmd::List(inner.list.clone()),
        Cmd::Restore,
        fill(0.0, 0.0, outer.w, i.top, back),
        fill(0.0, i.top, i.left, inner.size.h, back),
        fill(outer.w - i.right, i.top, i.right, inner.size.h, back),
        fill(0.0, outer.h - i.bottom, outer.w, i.bottom, back),
    ];
    let room = outer.w - i.right - 3.0 * BUTTON - 20.0;
    if room > 0.0 && !look.title.is_empty() {
        let font = FontSpec { pixel_size: 13.0, weight: 500, ..FontSpec::default() };
        let request = TextRequest {
            width: Some(room),
            elide: Elide::Right,
            align: HAlign::Left,
            ..TextRequest::new(look.title, font)
        };
        cmds.push(Cmd::from(TextCmd {
            layout: text.layout(&request),
            origin: Point::new(12.0, 7.0),
            color: ink,
            style: TextStyleEffect::Normal,
            render: TextRender::Native,
            selection: None,
        }));
    }
    for (n, button) in [Part::Close, Part::Maximize, Part::Minimize].into_iter().enumerate() {
        let left = outer.w - i.right - BUTTON * (n + 1) as f64;
        if look.hover == Some(button) {
            cmds.push(fill(left, 0.0, BUTTON, i.top, Color { a: 0.15, ..ink }));
        }
        let (x, y) = (left + BUTTON / 2.0, BAR / 2.0);
        let p = |dx: f64, dy: f64| Point::new(x + dx, y + dy);
        let path = match button {
            Part::Close => vec![
                PathEl::Move(p(-4.5, -4.5)),
                PathEl::Line(p(4.5, 4.5)),
                PathEl::Move(p(4.5, -4.5)),
                PathEl::Line(p(-4.5, 4.5)),
            ],
            Part::Maximize => vec![
                PathEl::Move(p(-4.5, -4.5)),
                PathEl::Line(p(4.5, -4.5)),
                PathEl::Line(p(4.5, 4.5)),
                PathEl::Line(p(-4.5, 4.5)),
                PathEl::Close,
            ],
            _ => vec![PathEl::Move(p(-4.5, 4.5)), PathEl::Line(p(4.5, 4.5))],
        };
        let stroke = Stroke {
            width: 1.2,
            cap: Cap::Flat,
            join: Join::Miter,
            miter_limit: 4.0,
            dash: Vec::new(),
            dash_offset: 0.0,
        };
        cmds.push(Cmd::from(PathCmd {
            path: Rc::new(Path(path)),
            fill: None,
            stroke: Some((Paint::Solid(ink), stroke)),
            antialias: true,
        }));
    }
    Frame { list: Rc::new(DisplayList { cmds }), size: outer, clear: Color::TRANSPARENT }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grips_and_buttons_are_where_they_show() {
        let outer = Size::new(400.0, 300.0);
        let at = |x, y| part(Point::new(x, y), outer, WindowState::Normal);
        assert_eq!(at(200.0, 100.0), Part::Content);
        assert_eq!(at(200.0, 15.0), Part::Bar);
        assert_eq!(at(200.0, 1.0), Part::Edge(1));
        assert_eq!(at(1.0, 100.0), Part::Edge(2));
        assert_eq!(at(10.0, 299.0), Part::Edge(2 | 8));
        assert_eq!(at(399.0, 299.0), Part::Edge(4 | 8));
        assert_eq!(at(380.0, 15.0), Part::Close);
        assert_eq!(at(340.0, 15.0), Part::Maximize);
        assert_eq!(at(300.0, 15.0), Part::Minimize);
        let whole = |x, y, state| part(Point::new(x, y), outer, state);
        assert_eq!(whole(0.0, 299.0, WindowState::Maximized), Part::Content);
        assert_eq!(whole(399.0, 0.0, WindowState::Maximized), Part::Close);
        assert_eq!(whole(399.0, 0.0, WindowState::Fullscreen), Part::Content);
    }
}
