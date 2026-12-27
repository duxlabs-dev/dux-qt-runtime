use std::rc::Rc;

use dux_qt_runtime::native::rune::edit::TextEdit;
use dux_qt_runtime::native::rune::{Cursor, Cx, El, GrowthSpec, ScrollSpec, TextStyle, Tx, col, row, text, text_input};
use dux_qt_runtime::native::{Events, QmlView, Theme};

use crate::Palette;

const VIEWS: [(&str, &str); 4] = [("day", "Day"), ("week", "Week"), ("month", "Month"), ("agenda", "Agenda")];

#[derive(QmlView)]
#[qml(
    signal fn view_requested(view: String),
    signal fn message_sent(message: String),
    signal fn day_chosen(index: i32)
)]
pub struct RemoteView {
    month: String,
    view: String,
    days: String,
    reply: String,
    #[qml(theme)]
    theme: Rc<Theme<Palette>>,
    #[qml(events)]
    events: Events,
    #[qml(local)]
    draft: TextEdit,
}

impl RemoteView {
    fn label(&self, value: &str) -> El {
        text(value.to_owned()).font(self.theme.body).color(self.theme.tokens.ink)
    }

    fn button(&self, key: &str, label: &str, chosen: bool) -> El {
        let colors = &self.theme.tokens;
        let (fill, ink) = if chosen { (colors.accent, colors.on_accent) } else { (colors.raised, colors.ink) };
        row()
            .key(key.to_owned())
            .h(36.)
            .px(14.)
            .radius(18.)
            .center()
            .fill(fill)
            .hover_fill(fill.alpha(0.8))
            .child(self.label(label).color(ink))
            .role("button")
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
    }

    fn send(&mut self) {
        let message = self.draft.text.to_string();
        self.message_sent(message);
    }

    fn composer(&self) -> El {
        let colors = &self.theme.tokens;
        let input = text_input(&self.draft, self.theme.body)
            .key("message")
            .label("Message")
            .placeholder("Message for the calendar", colors.faint)
            .color(colors.ink)
            .caret_color(colors.accent)
            .single_line()
            .grow(1.)
            .on_edit(|s: &mut Self| &mut s.draft)
            .on_submit(|s: &mut Self, _: &mut Tx| s.send());
        let field = row().grow(1.).h(36.).px(14.).radius(18.).items_center().fill(colors.raised).child(input);
        let send = self.button("send", "Send", false).on_press(|s: &mut Self| s.send());
        row().w_full().gap(8.).child(field).child(send)
    }

    fn day(&self, index: usize) -> El {
        let colors = &self.theme.tokens;
        row()
            .w_full()
            .h(36.)
            .px(14.)
            .radius(8.)
            .items_center()
            .hover_fill(colors.raised)
            .child(self.label(self.days.lines().nth(index).unwrap_or_default()))
            .role("button")
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut Self| s.day_chosen(index as i32))
    }

    fn render(&self, _: &mut Cx<Self>) -> El {
        let colors = &self.theme.tokens;
        let title = TextStyle { size: 24., line_height: 0., ..self.theme.body };
        let views = VIEWS.map(|(id, name)| {
            self.button(id, name, self.view == id).on_press(move |s: &mut Self| s.view_requested(id.to_owned()))
        });
        let days = col().w_full().growth(GrowthSpec::default()).virtual_rows(
            self.days.lines().count(),
            36.,
            |_: &Self, index| index.to_string().into(),
            |s: &Self, index| s.day(index),
        );
        col()
            .w_full()
            .h_full()
            .padding(20.)
            .gap(14.)
            .fill(colors.surface)
            .child(text(self.month.clone()).font(title).color(colors.ink))
            .child(row().gap(6.).children(views))
            .child(self.composer())
            .child(self.label(&self.reply).color(colors.faint))
            .child(col().key("days").w_full().grow(1.).scroll(ScrollSpec { stick_bottom: false }).child(days))
    }
}
