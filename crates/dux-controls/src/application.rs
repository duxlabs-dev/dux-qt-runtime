//! An ApplicationWindow has an inset body. The window scene itself also hosts
//! the background, bars and popup overlay, outside that body.
use crate::control::CONTROL;
use dux_engine::{Native, Obj, Slot, Value, class};
use dux_quick::{
    item::{self, item as i},
    scene::{self, SceneChange},
    window::{WINDOW, window as w},
};
use dux_scene::Rect;
use std::{cell::Cell, rc::Rc};

class! {
    pub APPLICATION "ApplicationWindow": WINDOW, mod app {
        state: |_|Rc::new(Application::default());
        default: "contentData";
        attached: ATTACHED;
        props {
            BODY "contentItem":Ty::Object("Item"),flag::READONLY;
            DATA "contentData":Ty::List(""),flag::COMPUTED;
            BACKGROUND "background":Ty::Object("Item");
            MENU "menuBar":Ty::Object("Item");
            HEADER "header":Ty::Object("Item");
            FOOTER "footer":Ty::Object("Item");
            LEFT "leftPadding":Ty::Real,flag::RESET;
            RIGHT "rightPadding":Ty::Real,flag::RESET;
            TOP "topPadding":Ty::Real,flag::RESET;
            BOTTOM "bottomPadding":Ty::Real,flag::RESET;
            ACTIVE "activeFocusControl":Ty::Object("Item"),flag::READONLY|flag::COMPUTED;
            FONT "font":Ty::Font,flag::RESET;
            LOCALE "locale":Ty::Var,flag::COMPUTED|flag::RESET;
        }
    }
}
class! {
    ATTACHED "ApplicationWindowAttached", mod a {
        state: |_|Rc::new(Attached);
        props {
            WINDOW "window":Ty::Object("ApplicationWindow"),flag::COMPUTED|flag::READONLY;
            BODY "contentItem":Ty::Object("Item"),flag::COMPUTED|flag::READONLY;
            ACTIVE "activeFocusControl":Ty::Object("Item"),flag::COMPUTED|flag::READONLY;
            HEADER "header":Ty::Object("Item"),flag::COMPUTED|flag::READONLY;
            FOOTER "footer":Ty::Object("Item"),flag::COMPUTED|flag::READONLY;
            MENU "menuBar":Ty::Object("Item"),flag::COMPUTED|flag::READONLY;
        }
    }
}
struct Attached;
impl Native for Attached {
    fn complete(&self, a: &Obj) {
        if let Some(p) = a.parent().filter(item::is_item) {
            let weak = a.downgrade();
            item::watch(&p, move |_, change| {
                if change == item::Change::Scene
                    && let Some(a) = weak.upgrade()
                {
                    for slot in a::WINDOW..=a::MENU {
                        a.announce(slot)
                    }
                }
            });
        }
    }
    fn read(&self, a: &Obj, s: Slot) -> Value {
        let Some(win) = a
            .parent()
            .filter(item::is_item)
            .and_then(|p| scene::of(&p))
            .and_then(|s| s.owner())
            .filter(|w| w.is_class(&APPLICATION))
        else {
            return Value::Null;
        };
        match s {
            a::WINDOW => win.into(),
            a::BODY => win.read(app::BODY),
            a::ACTIVE => win.read(app::ACTIVE),
            a::HEADER => win.read(app::HEADER),
            a::FOOTER => win.read(app::FOOTER),
            a::MENU => win.read(app::MENU),
            _ => Value::Undefined,
        }
    }
}

#[derive(Default)]
struct Application {
    locale: crate::inherited_locale::Kept,
    explicit: Cell<u8>,
    fixed: Cell<u8>,
    busy: Cell<bool>,
}

pub(crate) fn locale(o: &Obj) -> Option<&crate::inherited_locale::Kept> {
    Some(&o.state::<Application>()?.locale)
}

fn layout(o: &Obj) {
    let Some(body) = o.obj(app::BODY) else { return };
    let state = o.state::<Application>().unwrap();
    if !o.is_complete() || state.busy.replace(true) {
        return;
    }
    let (w, h) = (o.num(w::WIDTH), o.num(w::HEIGHT));
    if let Some(surface) = item::parent_item(&body) {
        item::set_size(&surface, w, h);
    }
    let region = |slot, y: f64| {
        let Some(part) = o.obj(slot) else { return 0. };
        let height = if item::wants_visible(&part) { part.num(i::HEIGHT) } else { 0. };
        let y = if slot == app::FOOTER { h - height } else { y };
        let width = if state.fixed.get() & (1 << (slot - app::MENU)) != 0 { part.num(i::WIDTH) } else { w };
        part.set_together(&[(i::Y, y.into()), (i::WIDTH, width.into())]);
        height
    };
    let menu = region(app::MENU, 0.);
    let top = menu + region(app::HEADER, menu);
    let bottom = region(app::FOOTER, 0.);
    for (s, value) in [(app::TOP, top), (app::BOTTOM, bottom), (app::LEFT, 0.), (app::RIGHT, 0.)] {
        if state.explicit.get() & (1 << (s - app::LEFT)) == 0 && value != o.num(s) {
            o.set_quiet(s, value);
            o.announce(s)
        }
    }
    let (x, y) = (o.num(app::LEFT), o.num(app::TOP));
    item::set_geometry(
        &body,
        Rect::new(x, y, (w - x - o.num(app::RIGHT)).max(0.), (h - y - o.num(app::BOTTOM)).max(0.)),
    );
    if let Some(bg) = o.obj(app::BACKGROUND) {
        item::set_geometry(&bg, Rect::new(0., 0., w, h))
    }
    state.busy.set(false);
}
impl Native for Application {
    fn begin(&self, o: &Obj) {
        if let Some(font) = crate::style::font(o) {
            o.set_quiet(app::FONT, Value::Font(font))
        }
        // Keep even high-z application content in one stacking context below
        // the window overlay. The inset body and bars share this surface.
        let surface = crate::child(o, &item::ITEM);
        item::set_parent_item(&surface, o.obj(w::CONTENT_ITEM).as_ref());
        let body = crate::child(&surface, &item::ITEM);
        // Qt shows it to assistive technology.
        body.attached(&dux_quick::attached::ACCESS);
        o.set_quiet(app::BODY, body);
        let weak = o.downgrade();
        if let Some(s) = dux_quick::window::scene_of(o) {
            s.watch(move |_, change| {
                if let Some(o) = weak.upgrade() {
                    match change {
                        SceneChange::Size if o.is_complete() => layout(&o),
                        SceneChange::FocusItem => o.announce(app::ACTIVE),
                        _ => {}
                    }
                }
            });
        }
    }
    fn complete(&self, o: &Obj) {
        for slot in app::MENU..=app::FOOTER {
            if o.obj(slot).is_some_and(|part| item::has_width(&part)) {
                self.fixed.set(self.fixed.get() | (1 << (slot - app::MENU)))
            }
        }
        layout(o)
    }
    fn append(&self, o: &Obj, s: Slot, part: &Obj) -> bool {
        if s != app::DATA {
            return false;
        }
        if let Some(body) = o.obj(app::BODY) {
            if item::is_item(part) && !item::is_laid_out(part) {
                // A popup.
                item::set_parent_item(part, Some(&body))
            }
            dux_engine::create::append(&body, i::DATA, part)
        }
        true
    }
    fn read(&self, o: &Obj, s: Slot) -> Value {
        if s == app::LOCALE {
            return crate::inherited_locale::read(o);
        }
        if s == app::DATA {
            return o.obj(app::BODY).map(|body| body.get(i::DATA)).unwrap_or_default();
        }
        if s != app::ACTIVE {
            return Value::Undefined;
        }
        let mut at = o.obj(w::ACTIVE_FOCUS_ITEM);
        while let Some(p) = at {
            if p.is_class(&CONTROL) || p.get_named("placeholderText").is_some() {
                return p.into();
            }
            at = item::parent_item(&p)
        }
        Value::Null
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == app::FONT {
            return crate::inherited_font::filter(o, s, v);
        }
        if s == app::LOCALE {
            crate::inherited_locale::write(o, Some(v));
            return None;
        }
        if (app::LEFT..=app::BOTTOM).contains(&s) {
            self.explicit.set(self.explicit.get() | (1 << (s - app::LEFT)));
        }
        Some(v)
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        if s == app::FONT {
            o.set(s, Value::Font(Default::default()));
            return true;
        }
        if s == app::LOCALE {
            crate::inherited_locale::write(o, None);
            return true;
        }
        if !(app::LEFT..=app::BOTTOM).contains(&s) {
            return false;
        }
        self.explicit.set(self.explicit.get() & !(1 << (s - app::LEFT)));
        layout(o);
        true
    }
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        if s == app::FONT {
            crate::inherited_font::window_changed(o)
        }
        if (app::MENU..=app::FOOTER).contains(&s) && o.is_complete() {
            let mask = 1 << (s - app::MENU);
            self.fixed.set(
                (self.fixed.get() & !mask) | if o.obj(s).is_some_and(|part| item::has_width(&part)) { mask } else { 0 },
            );
        }
        if (app::BACKGROUND..=app::FOOTER).contains(&s) {
            if let Some(p) = old.as_object() {
                item::set_parent_item(&p, None)
            }
            if let Some(p) = o.obj(s) {
                item::set_parent_item(&p, o.obj(app::BODY).as_ref().and_then(item::parent_item).as_ref());
                if s == app::BACKGROUND {
                    p.set(i::Z, -1.)
                }
                // In the order they are read.
                let next = [app::HEADER, app::BODY].into_iter().filter(|n| s == app::MENU || *n != app::HEADER);
                if matches!(s, app::MENU | app::HEADER)
                    && let Some(next) = next.filter_map(|n| o.obj(n)).next()
                {
                    item::place(&p, &next, false)
                }
                let weak = o.downgrade();
                item::watch(&p, move |part, change| {
                    if matches!(change, item::Change::Geometry(_) | item::Change::Visible)
                        && let Some(o) = weak.upgrade()
                        && o.obj(s).as_ref() == Some(part)
                    {
                        layout(&o)
                    }
                });
            }
        }
        if o.is_complete() && matches!(s, w::WIDTH | w::HEIGHT | app::BACKGROUND..=app::BOTTOM) {
            layout(o)
        }
    }
}
