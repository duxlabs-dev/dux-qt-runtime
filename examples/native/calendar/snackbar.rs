use std::rc::Rc;

use dux_qt_runtime::native::rune::{Cursor, Cx, El, row, text};
use dux_qt_runtime::native::{Events, QmlView, Theme};

use crate::Palette;

#[derive(QmlView)]
#[qml(signal fn triggered())]
pub struct SnackbarView {
    message: String,
    action: String,
    #[qml(theme)]
    theme: Rc<Theme<Palette>>,
    #[qml(events)]
    events: Events,
}

impl SnackbarView {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let colors = &self.theme.tokens;
        let label = |value: &str| text(value.to_owned()).font(self.theme.body).color(colors.on_toast);
        let action = (!self.action.is_empty()).then(|| {
            row()
                .key("action")
                .h(32.)
                .px(12.)
                .radius(16.)
                .center()
                .fill(colors.on_toast.alpha(0.12))
                .hover_fill(colors.on_toast.alpha(0.24))
                .child(label(&self.action))
                .role("button")
                .focusable(true)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut Self| s.triggered())
        });
        let bar = row()
            .h(48.)
            .px(16.)
            .gap(12.)
            .radius(4.)
            .items_center()
            .fill(colors.toast)
            .child(label(&self.message))
            .children(action);
        row().items_start().child(bar)
    }
}
