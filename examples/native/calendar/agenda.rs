use std::rc::Rc;

use dux_qt_runtime::native::engine::Obj;
use dux_qt_runtime::native::rune::{
    Cursor, Cx, El, Mods, PointerPress, ScrollFade, ScrollSpec, Tx, col, el, row, text,
};
use dux_qt_runtime::native::{Color, Events, Mount, Pictures, QmlView, Record, Size, Theme, color};

use crate::Palette;

const LIST: &str = "agenda";
const CARD_HEIGHT: f32 = 76.;
const TIME_WIDTH: f32 = 84.;
const HATCH: f64 = 640.;
const HATCHES: usize = 6;

const SHIFT: i32 = 0x0200_0000;
const CONTROL: i32 = 0x0400_0000;

#[derive(QmlView)]
#[qml(
    instant,
    notch = 60.,
    scroll_bar = LIST,
    signal fn event_pressed(day: i32, index: i32, modifiers: i32),
    signal fn event_asked(day: i32, index: i32, x: f32, y: f32),
    signal fn day_asked(day: i32, x: f32, y: f32),
    method fn reveal(key: String)
)]
pub struct AgendaList {
    days: Rc<[Record]>,
    selected: Rc<[String]>,
    notice: String,
    fade: f32,
    #[qml(theme)]
    theme: Rc<Theme<Palette>>,
    #[qml(pictures)]
    pictures: Pictures,
    #[qml(events)]
    events: Events,
}

fn qt_modifiers(mods: Mods) -> i32 {
    let bit = |is_held, bit| if is_held { bit } else { 0 };
    bit(mods.shift, SHIFT) | bit(mods.cmd, CONTROL)
}

fn stripes(ink: Color) -> String {
    let size = HATCH as i32;
    let lines: String = (0..size / 4).map(|i| format!("M{0} 0 0 {0}", i * 8)).collect();
    let [r, g, b] = [ink.r, ink.g, ink.b].map(|v| (v * 255.).round() as u8);
    format!(
        "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}'>\
         <path d='{lines}' stroke='%23{r:02x}{g:02x}{b:02x}' stroke-width='2'/></svg>"
    )
}

impl AgendaList {
    fn reveal(object: &Obj, key: String) {
        Mount::<Self>::update(object, |_, tx| tx.scroll_into_view_in(LIST, key));
    }

    fn dot(ink: Color) -> El {
        el().size(8., 8.).radius(4.).fill(color(ink))
    }

    fn hatch(&self, ink: Color) -> Option<El> {
        let picture = self.pictures.get(&stripes(ink), Size::new(HATCH, HATCH))?;
        let tile = || el().size(HATCH as f32, HATCH as f32).pixels(&picture);
        Some(row().absolute(0., 0.).opacity(0.15).children((0..HATCHES).map(|_| tile())))
    }

    fn shared_with(&self, event: &Record) -> El {
        let others = event.get::<Rc<[Color]>>("others");
        let dots = others.iter().map(|&ink| Self::dot(ink).border(1., self.theme.tokens.surface));
        row().absolute(0., 0.).w_full().padding(8.).justify_end().child(row().gap(-3.).children(dots))
    }

    fn time(&self, event: &Record) -> El {
        let colors = &self.theme.tokens;
        let length = event.get::<String>("length");
        let length = (!length.is_empty()).then(|| text(length).font(colors.faces.small).color(colors.faint).w_full());
        col()
            .w(TIME_WIDTH)
            .gap(2.)
            .child(text(event.get::<String>("time")).font(self.theme.mono).color(colors.ink).w_full())
            .children(length)
    }

    fn place(&self, place: String) -> El {
        let colors = &self.theme.tokens;
        row()
            .w_full()
            .gap(4.)
            .items_center()
            .child(row().size(16., 16.).center().child(text("place").font(self.theme.icon).color(colors.faint)))
            .child(text(place).font(colors.faces.small).color(colors.faint).truncate().grow(1.))
    }

    fn details(&self, event: &Record, is_declined: bool) -> El {
        let colors = &self.theme.tokens;
        let title = event.get::<String>("title");
        let length = title.len();
        let title = text(title).font(colors.faces.large).max_lines(2).w_full();
        let title =
            if is_declined { title.color(colors.faint).strike(0, length, None) } else { title.color(colors.ink) };
        let some = |name: &str| Some(event.get::<String>(name)).filter(|value| !value.is_empty());
        let note =
            some("note").map(|note| text(note).font(colors.faces.small).color(colors.faint).max_lines(2).w_full());
        let calendar = row()
            .gap(8.)
            .items_center()
            .child(Self::dot(event.get("color")))
            .child(text(event.get::<String>("calendar")).font(colors.faces.small).color(colors.faint));
        col()
            .grow(1.)
            .min_w(0.)
            .gap(4.)
            .child(title)
            .children(some("place").map(|place| self.place(place)))
            .children(note)
            .child(calendar)
    }

    fn card(&self, day: i32, index: i32, event: &Record) -> El {
        let colors = &self.theme.tokens;
        let ink = event.get::<Color>("color");
        let reply = event.get::<String>("reply");
        let key = event.get::<String>("key");
        let is_selected = self.selected.contains(&key);
        let is_declined = reply == "declined";
        let (border, line) = match (is_selected, reply.as_str()) {
            (true, _) => (2., colors.accent),
            (_, "needs-action") => (1., color(ink)),
            _ => (0., colors.accent),
        };
        let content = row()
            .w_full()
            .min_h(CARD_HEIGHT)
            .padding(12.)
            .gap(12.)
            .items_center()
            .child(el().size(4., 44.).radius(2.).fill(color(ink)))
            .child(self.time(event))
            .child(self.details(event, is_declined));
        let card = col()
            .key(key)
            .w_full()
            .radius(colors.rounding)
            .clip_rounded(colors.rounding)
            .fill(if is_selected { colors.chosen } else { colors.card })
            .hover_fill(if is_selected { colors.chosen } else { colors.card_hover })
            .opacity(if is_declined && !is_selected { 0.6 } else { 1. })
            .children((reply == "tentative").then(|| self.hatch(ink)).flatten())
            .child(content)
            .child(self.shared_with(event))
            .role("button")
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut Self, tx: &mut Tx| s.event_pressed(day, index, qt_modifiers(tx.mods())))
            .on_secondary_press(move |s: &mut Self, at: PointerPress, _| s.event_asked(day, index, at.x, at.y));
        if border > 0. { card.border(border, line) } else { card }
    }

    fn day(&self, index: usize, day: &Record) -> El {
        let colors = &self.theme.tokens;
        let at = index as i32;
        let heading = text(day.get::<String>("label"))
            .font(colors.faces.large)
            .color(colors.ink)
            .w_full()
            .role("heading")
            .on_secondary_press(move |s: &mut Self, p: PointerPress, _| s.day_asked(at, p.x, p.y));
        let events = day.get::<Rc<[Record]>>("events");
        let cards = events.iter().enumerate().map(|(i, event)| self.card(at, i as i32, event));
        col().key(day.get::<String>("key")).w_full().gap(8.).child(heading).children(cards)
    }

    fn render(&self, _: &mut Cx<Self>) -> El {
        let days = self.days.iter().enumerate().map(|(index, day)| self.day(index, day));
        let notice = self
            .days
            .is_empty()
            .then(|| text(self.notice.clone()).font(self.theme.body).color(self.theme.tokens.faint).w_full());
        col()
            .key(LIST)
            .w_full()
            .h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .scroll_fade(ScrollFade::strength(self.fade).with_end(ScrollFade::strength(0.)))
            .child(col().w_full().gap(12.).children(notice).children(days))
    }
}
