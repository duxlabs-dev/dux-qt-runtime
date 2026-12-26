//! What windows tell `Qt.application`, and `Qt.inputMethod`.

use dux_engine::{Engine, Native, Obj, Slot, Value, builtin, class, qt_api};
use dux_scene::{ApplicationState, Rect};
use std::rc::Rc;

use crate::field;
use crate::host;
use crate::item::{self, item as i};
use crate::scene::{self, Scene, input};

class! {
    /// `InputMethod`, and what `Qt.inputMethod` gives.
    pub INPUT_METHOD "QInputMethod": builtin::QT_OBJECT, mod method {
        kind: Kind::Singleton;
        state: |_| Rc::new(InputMethod);
        props {
            CURSOR_RECTANGLE "cursorRectangle": Ty::Rect, flag::READONLY | flag::COMPUTED;
            ANCHOR_RECTANGLE "anchorRectangle": Ty::Rect, flag::READONLY | flag::COMPUTED;
            KEYBOARD_RECTANGLE "keyboardRectangle": Ty::Rect, flag::READONLY;
            INPUT_ITEM_CLIP_RECTANGLE "inputItemClipRectangle": Ty::Rect, flag::READONLY;
            VISIBLE "visible": Ty::Bool, flag::READONLY;
            ANIMATING "animating": Ty::Bool, flag::READONLY;
            LOCALE "locale": Ty::Var, flag::READONLY | flag::COMPUTED;
            INPUT_DIRECTION "inputDirection": Ty::Enum("LayoutDirection"), flag::READONLY;
        }
        methods {
            // A desktop's input method has no keyboard of its own to show.
            "show()" => |_, _| Ok(Value::Undefined);
            "hide()" => |_, _| Ok(Value::Undefined);
            "update(Qt::InputMethodQueries)" => |o, _| {
                with_focus(o.engine(), |s, _| s.update_ime());
                Ok(Value::Undefined)
            };
            "reset()" => |o, _| end(o.engine(), false);
            "commit()" => |o, _| end(o.engine(), true);
            "invokeAction(QInputMethod::Action,int)" => |_, _| Ok(Value::Undefined);
        }
        enums { "Action" { Click = 0, ContextMenu = 1 } }
    }
}

struct InputMethod;

impl Native for InputMethod {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        let e = o.engine();
        if slot == method::LOCALE {
            let locale = e.global("Qt").and_then(|q| q.as_object()).and_then(|q| e.invoke(&q, "locale", &[]));
            return locale.and_then(Result::ok).unwrap_or_default();
        }
        let mut found = Rect::default();
        with_focus(e, |_, item| {
            let Some(ime) = input(item).and_then(|i| i.ime_state(item)) else { return };
            found = if slot == method::ANCHOR_RECTANGLE && item.is_class(&field::FIELD) {
                let anchor = field::read(item, |e| e.anchor());
                item::to_scene(item).map_rect(field::rectangle(item, anchor))
            } else {
                ime.caret
            };
        });
        Value::rect(found)
    }
}

/// The item that has the keyboard, in whichever window.
fn with_focus(e: &Engine, f: impl FnOnce(&Scene, &Obj)) {
    let all = scene::all(e);
    if let Some(s) = all.iter().find(|s| s.content().flag(i::FOCUS))
        && let Some(item) = s.focus_item()
    {
        f(s, &item);
    }
}

fn end(e: &Engine, commit: bool) -> Result<Value, dux_engine::Error> {
    with_focus(e, |s, item| {
        if let Some(i) = input(item) {
            i.ime_end(item, commit);
        }
        s.update_ime();
    });
    Ok(Value::Undefined)
}

pub(crate) fn active_changed(e: &Engine) {
    let active = scene::all(e).iter().any(Scene::is_active);
    let desktop = || host::platform(e).map_or(ApplicationState::Inactive, |p| p.application_state());
    let state = if active { ApplicationState::Active } else { desktop() };
    qt_api::application(e).set(qt_api::application::STATE, state as i32);
}

class! {
    APPLICATION "Application": qt_api::APPLICATION, mod application {
        kind: Kind::Singleton;
        state: |_| Rc::new(Application);
    }
}

struct Application;
impl Native for Application {
    fn begin(&self, o: &Obj) {
        // Qt Quick exposes a separate singleton over the same application state.
        let app = qt_api::application(o.engine());
        for slot in qt_api::application::NAME..=qt_api::application::HINTS {
            o.set_quiet(slot, app.get(slot));
            let weak = o.downgrade();
            app.on(item::changed(slot), move |app, _| {
                if let Some(o) = weak.upgrade() {
                    o.set(slot, app.get(slot))
                }
            });
        }
        let weak = o.downgrade();
        app.on(qt_api::application::ABOUT_TO_QUIT, move |_, args| {
            if let Some(o) = weak.upgrade() {
                o.emit(qt_api::application::ABOUT_TO_QUIT, args)
            }
        });
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if (qt_api::application::NAME..=qt_api::application::DOMAIN).contains(&slot) {
            qt_api::application(o.engine()).set(slot, o.get(slot));
        }
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Application", &APPLICATION), ("InputMethod", &INPUT_METHOD)]);
    if let Some(qt) = e.global("Qt").and_then(|q| q.as_object())
        && let Ok(method) = e.singleton(&e.native_type(&INPUT_METHOD))
    {
        qt.set_quiet(builtin::qt::INPUT_METHOD, Value::Object(method));
    }
}
