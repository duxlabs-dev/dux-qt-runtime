//! Editors use the same row context as the cell, but have their own lifetime.
use super::*;
use crate::keys::{KEY_DOWN, KEY_ENTER, KEY_ESCAPE, KEY_F2, KEY_LEFT, KEY_RETURN, KEY_RIGHT, KEY_UP};
use dux_scene::Modifiers;
pub(super) struct Editor {
    pub cell: (usize, usize),
    pub source: Delegates,
    item: Obj,
}
pub fn open(o: &Obj, a: &[Value]) -> Value {
    let (c, r) = from_index(o, a);
    let s = state(o);
    let cell = (c as usize, r as usize);
    let Some(parent) = s.items.borrow().get(&cell).cloned() else { return Value::Undefined };
    let Some(component) = parent.attached(&ATT).obj(att::EDIT) else { return Value::Undefined };
    close(o, false);
    let Some(model) = s.adapter.get() else { return Value::Undefined };
    let source = Delegates::new(o);
    source.set_model(&model.clone().into());
    source.set_delegate(Some(component));
    let listener: Listener = Rc::new(move |e| {
        if let Event::Init(_, p) = e
            && item::is_item(p)
        {
            p.set_parent(Some(&parent));
            item::set_parent_item(p, Some(&parent));
            let r = item::geometry(&parent);
            item::set_geometry(p, Rect::new(0., 0., r.w, r.h));
        }
    });
    source.watch(&listener);
    let i = cell.0.saturating_mul(o.num(t::ROWS) as usize).saturating_add(cell.1);
    if let Some(item) = source.object(i, Mode::Now).filter(item::is_item) {
        s.editor.replace(Some(Editor { cell, source, item: item.clone() }));
        s.adapter().notify();
        crate::focus::force(&item, 7)
    } else {
        source.clear()
    }
    Value::Undefined
}
pub fn close(o: &Obj, commit: bool) -> Value {
    let s = state(o);
    if let Some(editor) = s.editor.take() {
        if commit {
            editor.item.attached(&ATT).emit(att::COMMIT, &[])
        }
        editor.source.clear();
        s.adapter().notify();
    }
    Value::Undefined
}
pub fn key(o: &Obj, e: &dux_scene::KeyEvent) -> bool {
    if !e.pressed {
        return false;
    }
    if state(o).editor.borrow().is_some() {
        if matches!(e.key, KEY_ESCAPE | KEY_RETURN | KEY_ENTER) {
            close(o, e.key != KEY_ESCAPE);
            return true;
        }
        return false;
    }
    let mut row = o.num(t::CURRENT_ROW) as i32;
    let mut col = o.num(t::CURRENT_COLUMN) as i32;
    if matches!(e.key, KEY_F2 | KEY_RETURN | KEY_ENTER) && o.num(t::TRIGGERS) as i32 & 8 != 0 {
        open(o, &[model_index(o, &[row.into(), col.into()])]);
        return state(o).editor.borrow().is_some();
    }
    if !o.flag(t::KEYS) {
        return false;
    }
    let Some(m) = o.obj(t::SELECTION) else { return false };
    match e.key {
        KEY_UP => row -= 1,
        KEY_DOWN => row += 1,
        KEY_LEFT => col -= 1,
        KEY_RIGHT => col += 1,
        _ => return false,
    }
    row = row.max(0);
    col = col.max(0);
    if row >= o.num(t::ROWS) as i32 || col >= o.num(t::COLUMNS) as i32 {
        return false;
    }
    navigate(o, &m, (col, row), e.modifiers.0);
    position(o, (col, row), &[8192.into()]);
    true
}
fn navigate(o: &Obj, m: &Obj, (col, row): Coord, modifiers: u32) {
    if let Some(dux_engine::Member::Method(i)) = m.ty().member(Atom::new("setCurrentIndex")) {
        let behavior = o.num(t::BEHAVIOR) as i32;
        let axis = match behavior {
            2 => 32,
            3 => 64,
            _ => 0,
        };
        let flags = if behavior != 0 && modifiers & Modifiers::CONTROL.0 != 0 {
            8 | axis
        } else if behavior != 0 && modifiers & Modifiers::SHIFT.0 != 0 {
            2 | axis
        } else {
            1
        };
        let _ = m.call_method(i, &[model_index(o, &[row.into(), col.into()]), flags.into()]);
    }
}
pub fn tap(o: &Obj, e: &crate::pointer::Pointer) {
    use dux_engine::qt_api::{hints, style_hints};
    if !o.flag(t::POINTER) || (!e.is_touch() && e.button != 1) {
        return;
    }
    let hints = style_hints(o.engine());
    let threshold = hints.num(hints::DRAG_DISTANCE);
    if (e.scene.x - e.press.x).abs().max((e.scene.y - e.press.y).abs()) > threshold {
        return;
    }
    let p = e.at(&scroll::content(o));
    let (col, row) = point(&[hit(o, &[Value::Point(p)])]);
    if col < 0 || row < 0 {
        return;
    }
    let s = state(o);
    let last = s.last_tap.replace(Some(((col, row), e.time_ms)));
    let double = last.is_some_and(|(cell, ms)| {
        cell == (col, row) && e.time_ms.saturating_sub(ms) <= hints.num(hints::DOUBLE_CLICK) as u64
    });
    if double {
        s.last_tap.set(None)
    }
    let triggers = o.num(t::TRIGGERS) as i32;
    let edit = triggers & 1 != 0
        || double && triggers & 2 != 0
        || triggers & 4 != 0 && sync::selected(o, col as usize, row as usize);
    let editing = s.editor.borrow().as_ref().map(|e| e.cell);
    if editing == Some((col as usize, row as usize)) {
        return;
    }
    if editing.is_some() {
        close(o, false);
    }
    crate::focus::force(o, 0);
    if let Some(m) = o.obj(t::SELECTION) {
        navigate(o, &m, (col, row), e.modifiers)
    }
    if edit {
        open(o, &[model_index(o, &[row.into(), col.into()])]);
    }
}
