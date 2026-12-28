use std::rc::Rc;

use dux_qt_runtime::native::engine::{Engine, Obj, Value, class};
use dux_qt_runtime::native::rune::{Color, Cx, El, el, row};
use dux_qt_runtime::native::{ITEM, Mount, QmlElement, View};
use dux_qt_runtime::url_of;

class! {
    NOTE "ReadingNote": ITEM, mod note {
        state: |_| Mount::<Note>::create();
    }
}

pub fn register(engine: &Engine) {
    engine.register("Reading", &[], &[("ReadingNote", &NOTE)]);
}

struct Note(Option<QmlElement>);

impl View for Note {
    fn new(host: &Obj) -> Self {
        let path = super::directory().join("Hint.qml");
        let inputs = [("hint", Value::String(Rc::from("Press to log a book")))];
        match Mount::<Self>::component(host, "hint", &url_of(&path), &inputs) {
            Ok(child) => Self(Some(child)),
            Err(errors) => {
                for error in errors {
                    host.engine().warn(&error);
                }
                Self(None)
            }
        }
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        let divider = || el().size(28., 1.).fill(Color::srgba_u8(70, 83, 101, 255));
        let hint = self.0.as_ref().map(QmlElement::element);
        let line = row().items_center().gap(10.).child(divider()).children(hint).child(divider());
        row().items_start().child(line)
    }
}
