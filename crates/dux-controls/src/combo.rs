//! Model lookup is shared by array, object and native model delegates.
use crate::{
    buttons::{ABSTRACT, b, delegate},
    control::{CONTROL, c},
    done, number,
    popup::{self, MENU_ITEM, POPUP},
    register_types,
};
use dux_engine::models::{
    delegate_model::{DELEGATE_MODEL, delegate_model as dm},
    delegates::{Event, Listener},
    item_model::{self, TextMatch},
};
use dux_engine::{Atom, Engine, Font, Native, Obj, SigId, Slot, Value, class, model::Watcher, part};
use dux_quick::item::{self, item as i};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
pub fn register(e: &Engine) {
    register_types!(e, &[("ComboBox", &COMBO)])
}

class! {
    pub COMBO "ComboBox": CONTROL, mod cb {
        state: |_| Rc::new(Combo::default());
        props {
            PRESSED "pressed": Ty::Bool, flag::READONLY | flag::FINAL;
            COUNT "count": Ty::Int, flag::READONLY | flag::FINAL;
            CURRENT "currentIndex": Ty::Int, flag::FINAL => Def::Num(-1.);
            CURRENT_TEXT "currentText": Ty::String, flag::READONLY | flag::FINAL;
            HIGHLIGHT "highlightedIndex": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(-1.);
            DISPLAY "displayText": Ty::String, flag::RESET | flag::FINAL;
            MODEL "model": Ty::Var, flag::FINAL;
            DELEGATE_MODEL "delegateModel": Ty::Object(""), flag::READONLY | flag::FINAL;
            TEXT_ROLE "textRole": Ty::String, flag::FINAL;
            DELEGATE "delegate": Ty::Component, flag::FINAL;
            INDICATOR "indicator": Ty::Object("Item"), flag::FINAL | flag::DELAYED;
            POPUP "popup": Ty::Object("Popup"), flag::COMPUTED | flag::FINAL;
            EDITABLE "editable": Ty::Bool, flag::FINAL;
            EDIT "editText": Ty::String, flag::RESET | flag::FINAL;
            VALIDATOR "validator": Ty::Object(""), flag::FINAL;
            HINTS "inputMethodHints": Ty::Int, flag::FINAL;
            COMPOSING "inputMethodComposing": Ty::Bool, flag::FINAL;
            VALID "acceptableInput": Ty::Bool, flag::FINAL => Def::Bool(true);
            FLAT "flat": Ty::Bool, flag::FINAL;
            DOWN "down": Ty::Bool, flag::RESET | flag::FINAL;
            IND_W "implicitIndicatorWidth": Ty::Real, flag::FINAL;
            IND_H "implicitIndicatorHeight": Ty::Real, flag::FINAL;
            VALUE_ROLE "valueRole": Ty::String, flag::FINAL;
            CURRENT_VALUE "currentValue": Ty::Var, flag::FINAL => Def::Undefined;
            POLICY "implicitContentWidthPolicy": Ty::Int, flag::FINAL;
            HIGHLIGHT_HOVER "highlightOnHover": Ty::Bool => Def::Bool(true);
            SELECT_MOUSE "selectTextByMouse": Ty::Bool, flag::FINAL;
        }
        signals {
            ACTIVATED "activated"("index");
            HIGHLIGHTED "highlighted"("index");
            ACCEPTED "accepted";
        }
        methods {
            "textAt(int)" => |o, a| Ok(text(o, number(a, 0) as i32).into());
            "valueAt(int)" => |o, a| Ok(data(o, number(a, 0) as i32, cb::VALUE_ROLE));
            "indexOfValue(QVariant)" => |o, a| Ok(find_value(o, a.first().unwrap_or(&Value::Undefined)).into());
            "find(QString)(QString,Qt::MatchFlags)" => |o, a| {
                Ok(find(
                    o,
                    &a.first().unwrap_or(&Value::Undefined).text(),
                    a.get(1).map_or(16, |v| v.number() as i32),
                )
                .into())
            };
            "incrementCurrentIndex()" => |o, _| {
                advance(o, 1);
                done()
            };
            "decrementCurrentIndex()" => |o, _| {
                advance(o, -1);
                done()
            };
            "selectAll()" => |o, _| {
                if let Some(c) = o.obj(c::CONTENT)
                    && let Some(dux_engine::Member::Method(m)) = c.member(Atom::new("selectAll"))
                {
                    c.call_method(m, &[])?;
                }
                done()
            };
        }
        enums {
            "ImplicitContentWidthPolicy" {
                ContentItemImplicitWidth = 0, WidestText = 1, WidestTextWhenCompleted = 2
            }
        }
    }
}

/// Entries are what the delegate is made for.
fn count(o: &Obj) -> usize {
    if o.obj(cb::DELEGATE).is_none() {
        return 0;
    }
    match o.get(cb::MODEL) {
        Value::Js(v) => o.engine().js().get(&v, "length").number() as usize,
        Value::Array(a) => a.len(),
        Value::List(l) => l.len(),
        Value::Number(n) => n as usize,
        Value::Object(m) => m.as_model().map_or(0, |m| m.count()),
        _ => 0,
    }
}
fn data(o: &Obj, index: i32, slot: Slot) -> Value {
    if index < 0 || index as usize >= count(o) {
        return Value::Undefined;
    }
    let i = index as usize;
    let role = o.string(slot);
    let js = o.engine().js();
    let row = match o.get(cb::MODEL) {
        Value::Js(v) => js.get(&v, &index.to_string()),
        Value::Array(a) => a[i].clone(),
        Value::List(l) => Value::object(l.get(i)),
        Value::Number(_) => index.into(),
        Value::Object(m) => {
            if let Some(model) = m.as_model() {
                let key = if role.is_empty() {
                    let roles = model.roles();
                    if roles.len() == 1 { roles[0] } else { Atom::new("modelData") }
                } else {
                    Atom::new(&role)
                };
                return model.data(i, key);
            } else {
                return Value::Undefined;
            }
        }
        _ => return Value::Undefined,
    };
    if role.is_empty() || &*role == "modelData" {
        return row;
    }
    match row {
        Value::Js(v) => js.get(&v, &role),
        Value::Object(m) => m.get_named(&role).unwrap_or_default(),
        _ => Value::Undefined,
    }
}
fn text(o: &Obj, i: i32) -> Rc<str> {
    match data(o, i, cb::TEXT_ROLE) {
        Value::Null | Value::Undefined => "".into(),
        v => v.text(),
    }
}
fn find_value(o: &Obj, v: &Value) -> i32 {
    (0..count(o) as i32).find(|&i| data(o, i, cb::VALUE_ROLE).same(v)).unwrap_or(-1)
}
fn find(o: &Obj, wanted: &str, flags: i32) -> i32 {
    let how = flags & item_model::HOW;
    let rule = if how == item_model::REGULAR_EXPRESSION {
        // Unlike `QAbstractItemModel.match`, for all of the text.
        TextMatch::new(o, &format!("^(?:{wanted})$"), flags)
    } else {
        TextMatch::new(o, wanted, flags)
    };
    let fits = |t: &str| {
        if how == 0 {
            return t == wanted;
        }
        rule.fits(o, t).unwrap_or_else(|e| {
            o.engine().warn(&e);
            false
        })
    };
    (0..count(o) as i32).find(|&i| fits(&text(o, i))).unwrap_or(-1)
}
pub(crate) fn advance(o: &Obj, d: i32) {
    let i = o.num(cb::CURRENT) as i32 + d;
    if i >= 0 && i < count(o) as i32 {
        o.set(cb::CURRENT, i);
        o.emit(cb::ACTIVATED, &[i.into()])
    }
}
const NORMAL_WEIGHT: u16 = 400;

#[derive(Default)]
struct Combo {
    watcher: RefCell<Option<Watcher>>,
    typing: crate::editing::Typing,
    listener: RefCell<Option<Listener>>,
    /// The property the box itself is writing.
    writing: Cell<Option<Slot>>,
    /// Another write of the index came while one was told.
    told: Cell<u64>,
    display: Cell<bool>,
    selected: Cell<bool>,
    by_value: Cell<bool>,
    default_delegate: Cell<bool>,
    busy: Cell<bool>,
    explicit_down: Cell<bool>,
    /// The document's, or the style's once something asked for it.
    popup: RefCell<Option<Value>>,
    /// The pointer that pressed it is still down.
    held: Cell<bool>,
    /// `down` is being written after `pressed` or the popup.
    following: Cell<bool>,
    /// A key closed the popup, and its release is the box's too.
    closing_key: Cell<bool>,
}
impl Combo {
    fn put(&self, o: &Obj, s: Slot, v: impl Into<Value>) {
        self.writing.set(Some(s));
        o.set(s, v);
        self.writing.set(None)
    }
    fn refresh(&self, o: &Obj, reset: bool) {
        if self.busy.replace(true) {
            return;
        }
        let n = count(o);
        o.set(cb::COUNT, n);
        self.busy.set(false);
        let mut i = o.num(cb::CURRENT) as i32;
        if self.by_value.get() {
            i = find_value(o, &o.get(cb::CURRENT_VALUE))
        } else if n == 0 && o.obj(cb::DELEGATE).is_some() {
            i = -1
        } else if n > 0 && reset && (!self.selected.get() || i >= n as i32) {
            i = 0
        }
        self.show(o, i, true);
        dux_quick::item::update(o)
    }
    /// Tells of the index before what follows from it, as Qt does. A handler that sets another one tells the rest.
    fn show(&self, o: &Obj, i: i32, edit: bool) {
        let turn = self.told.get() + 1;
        self.told.set(turn);
        let by_value = self.by_value.get();
        let (text, value) = (text(o, i), data(o, i, cb::VALUE_ROLE));
        self.put(o, cb::CURRENT, i);
        for step in 0..4 {
            if self.told.get() != turn {
                return;
            }
            match step {
                0 => self.put(o, cb::CURRENT_TEXT, text.clone()),
                1 if !self.display.get() => self.put(o, cb::DISPLAY, text.clone()),
                2 if edit => o.set(cb::EDIT, text.clone()),
                3 if !by_value => self.put(o, cb::CURRENT_VALUE, value.clone()),
                _ => {}
            }
        }
    }
    /// A click on a button made for an entry chooses it, whichever view shows it.
    fn listen(&self, o: &Obj, model: &Obj) {
        let weak = o.downgrade();
        let listener: Listener = Rc::new(move |e| {
            let Event::Made(index, item) = e else { return };
            if !item.is_class(&ABSTRACT) {
                return;
            }
            if let Some(o) = weak.upgrade() {
                dress(&o, item, *index)
            }
            let weak = weak.clone();
            item.on(b::CLICKED, move |item, _| {
                let Some(o) = weak.upgrade() else { return };
                let entries = o.obj(cb::DELEGATE_MODEL);
                if let Some(index) = entries.and_then(|m| m.as_instances()?.index_of(item)) {
                    highlight(&o, index as i32);
                    choose(&o)
                }
            });
        });
        if let Some(entries) = model.as_instances() {
            entries.watch(&listener)
        }
        self.listener.replace(Some(listener));
    }
    fn model(&self, o: &Obj) {
        self.watcher.take();
        if let Some(d) = o.obj(cb::DELEGATE_MODEL) {
            d.set(dm::MODEL, o.get(cb::MODEL))
        }
        if o.is_complete() && o.num(cb::COUNT) > 0. {
            self.selected.set(false)
        }
        if let Some(m) = o.obj(cb::MODEL)
            && let Some(m) = m.as_model()
        {
            let w = o.downgrade();
            let watcher: Watcher = Rc::new(move |_| {
                if let Some(o) = w.upgrade() {
                    o.state::<Combo>().unwrap().refresh(&o, false);
                    dress_all(&o)
                }
            });
            m.watch(&watcher);
            self.watcher.replace(Some(watcher));
        }
        self.refresh(o, true)
    }
}
impl Native for Combo {
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if self.writing.get() == Some(s) {
            self.writing.set(None);
            return Some(v);
        }
        if s == cb::DISPLAY {
            self.display.set(true)
        }
        if s == cb::POPUP {
            self.popup.replace(Some(v.clone()));
        }
        if s == cb::DOWN && !self.following.get() {
            self.explicit_down.set(true)
        }
        if matches!(s, cb::CURRENT | cb::CURRENT_VALUE) {
            self.by_value.set(s == cb::CURRENT_VALUE);
            self.selected.set(true)
        }
        if s == cb::CURRENT_VALUE && o.is_complete() {
            if !o.get(s).same(&v) {
                self.put(o, s, v.clone());
            }
            self.show(o, find_value(o, &v), true);
            return None;
        }
        if s == cb::CURRENT && o.is_complete() {
            let index = v.number() as i32;
            if o.num(s) as i32 != index {
                self.show(o, index, true);
                item::update(o)
            }
            return None;
        }
        Some(v)
    }
    fn read(&self, o: &Obj, s: Slot) -> Value {
        if s == cb::POPUP { popup_value(o) } else { Value::Undefined }
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        if s == cb::DISPLAY {
            self.display.set(false);
            self.refresh(o, false);
            true
        } else if s == cb::DOWN {
            self.explicit_down.set(false);
            update_down(o);
            true
        } else {
            false
        }
    }
    fn complete(&self, o: &Obj) {
        if o.state::<crate::Styled>().is_some()
            && o.obj(cb::DELEGATE).is_none()
            && let Some(dux_engine::link::TypeLoc::Class(class)) = o
                .engine()
                .module(crate::style::of(o).uri())
                .and_then(|m| m.find(Atom::new(crate::style::of(o).entry())))
        {
            let component = dux_engine::builtin::component(
                o.engine(),
                dux_engine::Recipe::Type(o.engine().native_type(class)),
                Some(o),
            );
            o.set(cb::DELEGATE, component);
            self.default_delegate.set(true)
        }
        let model = crate::child(o, &DELEGATE_MODEL);
        model.set(dm::DELEGATE, o.get(cb::DELEGATE));
        o.set(cb::DELEGATE_MODEL, model.clone());
        self.listen(o, &model);
        self.model(o)
    }
    fn make_default(&self, o: &Obj, s: Slot) {
        if s == cb::POPUP {
            popup_value(o);
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == cb::POPUP
            && let Some(p) = o.obj(s).filter(|p| p.is_class(&POPUP))
        {
            follow_popup(o, &p)
        }
        if self.busy.get() || !o.is_complete() {
            return;
        }
        match s {
            cb::MODEL => self.model(o),
            cb::TEXT_ROLE | cb::VALUE_ROLE => self.refresh(o, false),
            cb::EDITABLE => crate::control::renew_field(o),
            cb::HIGHLIGHT => dress_all(o),
            cb::DELEGATE => {
                if let Some(d) = o.obj(cb::DELEGATE_MODEL) {
                    self.default_delegate.set(false);
                    d.set(dm::DELEGATE, o.get(s))
                }
            }
            cb::EDIT | cb::DISPLAY | cb::VALIDATOR | cb::HINTS | cb::DOWN => crate::editing::update_own(o),
            _ => {}
        }
    }
}

pub(crate) fn typing(o: &Obj) -> Option<&crate::editing::Typing> {
    o.state::<Combo>().map(|c| &c.typing)
}

pub(crate) fn entry_starting_with(o: &Obj, typed: &str) -> Option<Rc<str>> {
    let typed = typed.to_lowercase();
    (0..count(o) as i32).map(|i| text(o, i)).find(|t| !typed.is_empty() && t.to_lowercase().starts_with(&typed))
}

/// Return in the field: the entry that reads so, or none.
pub(crate) fn accept(o: &Obj, typed: &str) {
    let index = find(o, typed, item_model::FIXED_STRING);
    if index >= 0 {
        o.set(cb::CURRENT, index);
        o.set(cb::EDIT, text(o, index));
        return o.emit(cb::ACCEPTED, &[]);
    }
    o.emit(cb::ACCEPTED, &[]);
    o.state::<Combo>().unwrap().show(o, -1, false)
}

pub(crate) fn left(o: &Obj, typed: &str) {
    let index = find(o, typed, item_model::FIXED_STRING);
    if index >= 0 && index != o.num(cb::CURRENT) as i32 {
        o.set(cb::CURRENT, index);
        o.emit(cb::ACTIVATED, &[index.into()])
    }
}

/// What the style's delegate shows of its entry.
fn dress(o: &Obj, item: &Obj, index: usize) {
    if !o.state::<Combo>().unwrap().default_delegate.get() {
        return;
    }
    let highlighted = o.num(cb::HIGHLIGHT) == index as f64;
    let slot = if item.is_class(&MENU_ITEM) { popup::menu_item::HIGHLIGHT } else { delegate::HIGHLIGHT };
    item.set(b::TEXT, text(o, index as i32));
    item.set(slot, highlighted);
    item.set(c::HOVER_ENABLED, o.get(c::HOVER_ENABLED));
    if let Some(view) = made_popup(o).and_then(|p| view_in(&p)) {
        item.set(i::WIDTH, view.num(i::WIDTH))
    }
    let mut font = Font { given: part::WEIGHT, ..Default::default() };
    font.weight = if o.num(cb::CURRENT) == index as f64 { crate::style::of(o).chosen_weight() } else { NORMAL_WEIGHT };
    item.set(c::FONT, Value::Font(Rc::new(font)));
    if crate::style::of(o) == crate::Style::Material {
        crate::material::accentuate(item, o.num(cb::CURRENT) == index as f64)
    }
}

fn dress_all(o: &Obj) {
    let Some(view) = made_popup(o).and_then(|p| view_in(&p)) else { return };
    for (index, item) in dux_quick::views::rows(&view) {
        dress(o, &item, index)
    }
}

/// The style's own popup, made when it is first asked for, as in Qt.
fn popup_value(o: &Obj) -> Value {
    let state = o.state::<Combo>().unwrap();
    if let Some(v) = &*state.popup.borrow() {
        return v.clone();
    }
    if o.state::<crate::Styled>().is_none() {
        return Value::Null;
    }
    state.popup.replace(Some(Value::Null));
    let v = Value::object(make_popup(o));
    state.popup.replace(Some(v.clone()));
    v
}

pub(crate) fn made_popup(o: &Obj) -> Option<Obj> {
    o.state::<Combo>()?.popup.borrow().as_ref()?.as_object().filter(|p| p.is_class(&POPUP) && !p.is_destroyed())
}

fn make_popup(o: &Obj) -> Option<Obj> {
    use dux_engine::builtin;
    let url = format!("qrc:/controls/{}/ComboPopup.qml", crate::style::of(o).name());
    let document = builtin::component_from_url(o.engine(), &url, Some(o), None);
    let made = builtin::make(&document, None, |p| {
        p.set_parent(Some(o));
        if let Some(slot) = p.ty().slot(Atom::new("box")) {
            p.set(slot, o.clone())
        }
    });
    let p = made.map_err(|e| o.engine().warn(&e)).ok()?;
    popup::let_go_above(&p);
    follow_popup(o, &p);
    Some(p)
}

fn follow_popup(o: &Obj, p: &Obj) {
    use popup::popup::POLICY;
    if p.num(POLICY) == popup::CLOSES_BY_DEFAULT && p.binding(POLICY).is_none() {
        p.set(POLICY, popup::CLOSES_OUTSIDE_PARENT)
    }
    let owner = o.downgrade();
    let widths = owner.clone();
    p.on(SigId::changed(c::AVAILABLE_W), move |_, _| {
        if let Some(o) = widths.upgrade() {
            dress_all(&o)
        }
    });
    p.on(SigId::changed(i::VISIBLE), move |p, _| {
        let Some(o) = owner.upgrade().filter(|o| made_popup(o).as_ref() == Some(p)) else { return };
        let index = if p.flag(i::VISIBLE) { o.num(cb::CURRENT) } else { -1. };
        o.set(cb::HIGHLIGHT, index);
        update_down(&o);
        if index >= 0.
            && let Some(view) = view_in(p)
        {
            dux_quick::views::show_first(&view, index as usize)
        }
    });
}

/// The view that shows the entries, wherever in the popup it is.
fn view_in(p: &Obj) -> Option<Obj> {
    let mut left = vec![p.clone()];
    while let Some(at) = left.pop() {
        if dux_quick::views::is_view(&at) {
            return Some(at);
        }
        left.extend(item::children(&at).into_iter().rev())
    }
    None
}

fn shown_popup(o: &Obj) -> Option<Obj> {
    made_popup(o).filter(|p| p.flag(popup::popup::OPENED))
}

fn update_down(o: &Obj) {
    let state = o.state::<Combo>().unwrap();
    if state.explicit_down.get() {
        return;
    }
    let shown = made_popup(o).is_some_and(|p| p.flag(i::VISIBLE));
    state.following.set(true);
    o.set(cb::DOWN, o.flag(cb::PRESSED) || shown);
    state.following.set(false)
}

fn set_pressed(o: &Obj, on: bool) {
    o.set(cb::PRESSED, on);
    update_down(o)
}

fn toggle(o: &Obj) {
    if let Some(p) = o.obj(cb::POPUP).filter(|p| p.is_class(&POPUP)) {
        popup::show(&p, !p.flag(popup::popup::OPENED))
    }
}

/// Takes the highlighted entry and closes.
fn choose(o: &Obj) {
    let index = o.get(cb::HIGHLIGHT);
    o.set(cb::CURRENT, index.clone());
    o.emit(cb::ACTIVATED, &[index]);
    if let Some(p) = made_popup(o) {
        popup::show(&p, false)
    }
}

fn highlight(o: &Obj, index: i32) {
    if o.num(cb::HIGHLIGHT) as i32 != index {
        o.set(cb::HIGHLIGHT, index);
        o.emit(cb::HIGHLIGHTED, &[index.into()])
    }
}

pub(crate) fn pointer(o: &Obj, start: bool, end: bool, inside: bool) -> bool {
    let held = &o.state::<Combo>().unwrap().held;
    if !start && !held.get() {
        return false;
    }
    held.set(!end);
    if start && let Some(line) = crate::editing::field(o) {
        dux_quick::focus::set(&line, false, dux_quick::focus::BY_MOUSE)
    }
    set_pressed(o, inside && !end);
    if inside && end {
        toggle(o)
    }
    true
}

/// The focus goes, and what was begun with it.
pub(crate) fn lose(o: &Obj) {
    o.state::<Combo>().unwrap().held.set(false);
    if o.flag(cb::PRESSED) {
        set_pressed(o, false)
    }
}

/// To an entry, in the open popup or in the closed box.
fn go(o: &Obj, index: i32) {
    if !(0..count(o) as i32).contains(&index) {
        return;
    }
    if shown_popup(o).is_some() {
        return highlight(o, index);
    }
    if o.num(cb::CURRENT) as i32 != index {
        o.set(cb::CURRENT, index);
        o.emit(cb::ACTIVATED, &[index.into()])
    }
}

/// The next entry that starts with what was typed.
fn go_by_text(o: &Obj, typed: &str) {
    let from = o.num(if shown_popup(o).is_some() { cb::HIGHLIGHT } else { cb::CURRENT }) as i32 + 1;
    let (n, typed) = (count(o) as i32, typed.to_lowercase());
    let next = (0..n).map(|d| (from + d) % n).find(|i| text(o, *i).to_lowercase().starts_with(&typed));
    if let Some(index) = next {
        go(o, index)
    }
}

pub(crate) fn key(o: &Obj, k: &dux_scene::KeyEvent) -> bool {
    if k.pressed { key_pressed(o, k) } else { key_released(o, k) }
}

fn key_pressed(o: &Obj, k: &dux_scene::KeyEvent) -> bool {
    use crate::input::*;
    let editable = o.flag(cb::EDITABLE);
    let shown = shown_popup(o);
    let index = o.num(if shown.is_some() { cb::HIGHLIGHT } else { cb::CURRENT }) as i32;
    match k.key {
        SPACE | SELECT if !editable => {
            if !k.repeat {
                set_pressed(o, true)
            }
        }
        RETURN | ENTER => {
            if !k.repeat && shown.is_some() {
                set_pressed(o, true)
            }
        }
        popup::ESCAPE | BACK if let Some(p) = &shown => {
            o.state::<Combo>().unwrap().closing_key.set(true);
            popup::show(p, false)
        }
        UP => go(o, index - 1),
        DOWN => go(o, index + 1),
        HOME if !editable => go(o, 0),
        END if !editable => go(o, count(o) as i32 - 1),
        _ => {
            if !editable && k.text.chars().next().is_some_and(|c| !c.is_control()) {
                go_by_text(o, &k.text)
            }
            return false;
        }
    }
    true
}

fn key_released(o: &Obj, k: &dux_scene::KeyEvent) -> bool {
    use crate::input::*;
    match k.key {
        SPACE | SELECT | RETURN | ENTER if o.flag(cb::PRESSED) => {
            if shown_popup(o).is_some() {
                choose(o)
            } else {
                toggle(o)
            }
            set_pressed(o, false);
            true
        }
        RETURN | ENTER => true,
        popup::ESCAPE | BACK => o.state::<Combo>().unwrap().closing_key.take(),
        _ => false,
    }
}

/// What the text keeps free for the indicator.
pub(crate) fn indicator_room(o: &Obj) -> f64 {
    let width = match o.stored_obj(cb::INDICATOR) {
        Some(part) if !part.flag(i::VISIBLE) => return 0.,
        Some(part) if !part.is_class(&crate::control::PART) => part.num(i::WIDTH),
        None if o.is_complete() => return 0.,
        _ if crate::style::of(o) == crate::Style::Fusion => 20.,
        _ => 40.,
    };
    width + o.num(c::SPACING)
}
