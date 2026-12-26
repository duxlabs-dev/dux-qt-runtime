//! The items as assistive technology sees them: an [`AccessTree`] of what `Accessible` and the types themselves say.
//!
//! Nothing here runs before something asks for the tree. From then on each node follows the properties it was made
//! from, and a frame that finds a change sends the new tree. What Qt gives was recorded: tests/access of
//! dux-conformance.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use crate::projection::Projection;
use dux_engine::{Atom, Class, Engine, Error, Member, Native, Obj, SigId, Slot, Value, WeakObj, binding::Binding};
use dux_scene::{
    AccessAction, AccessLine, AccessNode, AccessRange, AccessTree, Affinity, Announcement, Color, FontSpec, Point, Rect,
};

use crate::attached::{ACCESS, access as a};
use crate::flickable::{self, flickable as f};
use crate::item::{self, item as i};
use crate::scene::{self, Scene, WeakScene};
use crate::{edit, field, focus, text, text_edit, text_input};

/// `Accessible.Role` by number, those that mean something here.
pub mod role {
    pub const MENU_BAR: u32 = 2;
    pub const SCROLL_BAR: u32 = 3;
    pub const WINDOW: u32 = 9;
    pub const CLIENT: u32 = 10;
    pub const POPUP_MENU: u32 = 11;
    pub const MENU_ITEM: u32 = 12;
    pub const TOOL_TIP: u32 = 13;
    pub const PANE: u32 = 16;
    pub const DIALOG: u32 = 18;
    pub const BORDER: u32 = 19;
    pub const GROUPING: u32 = 20;
    pub const SEPARATOR: u32 = 21;
    pub const TOOL_BAR: u32 = 22;
    pub const LINK: u32 = 30;
    pub const LIST_ITEM: u32 = 34;
    pub const PAGE_TAB: u32 = 37;
    pub const INDICATOR: u32 = 39;
    pub const STATIC_TEXT: u32 = 41;
    pub const EDITABLE_TEXT: u32 = 42;
    pub const BUTTON: u32 = 43;
    pub const CHECK_BOX: u32 = 44;
    pub const RADIO_BUTTON: u32 = 45;
    pub const COMBO_BOX: u32 = 46;
    pub const PROGRESS_BAR: u32 = 48;
    pub const DIAL: u32 = 49;
    pub const SLIDER: u32 = 51;
    pub const SPIN_BOX: u32 = 52;
    pub const PAGE_TAB_LIST: u32 = 60;
    pub const LAYERED_PANE: u32 = 128;
    pub const TERMINAL: u32 = 129;
    pub const SWITCH: u32 = 135;
}

/// What a type is without a word from `Accessible`, which wins where it says something.
///
/// The functions read properties with [`Obj::read`], so that the node follows them.
pub struct Nature {
    pub role: fn(&Obj) -> u32,
    /// Its items are in the tree without an `Accessible`.
    pub implicit: bool,
    /// Lies above the window's contents, wherever it was declared: popups follow all the rest, below the window itself.
    pub above: bool,
    /// Adds to what the role alone says.
    pub describe: fn(&Obj, &mut AccessNode),
    pub press: Option<fn(&Obj)>,
    /// By this many steps.
    pub step: Option<fn(&Obj, f64)>,
    pub set_value: Option<fn(&Obj, f64)>,
    /// Whose `Accessible` speaks for the item too: a button's action.
    pub relay: fn(&Obj) -> Option<Obj>,
}

impl Nature {
    pub const PLAIN: Self = Self {
        role: |_| role::CLIENT,
        implicit: true,
        above: false,
        describe: |_, _| {},
        press: None,
        step: None,
        set_value: None,
        relay: |_| None,
    };
}

static TEXT: Nature = Nature { role: |_| role::STATIC_TEXT, implicit: false, ..Nature::PLAIN };
pub static FIELD: Nature = Nature { role: |_| role::EDITABLE_TEXT, describe: field, ..Nature::PLAIN };

fn field(o: &Obj, n: &mut AccessNode) {
    if n.role != role::EDITABLE_TEXT {
        return;
    }
    use field::field as input;
    n.read_only = o.read(input::READ_ONLY).truthy();
    if o.is_class(&text_input::TEXT_INPUT) {
        n.value = o.read(text_input::text_input::DISPLAY_TEXT).to_string();
        o.read(text_input::text_input::ECHO);
        n.password = text_input::is_password(o);
    } else if field::read(o, |e| e.doc().is_some()) {
        // Not the HTML that `text` has.
        n.value = field::read(o, |e| e.text().to_owned());
    }
    if !n.password {
        let at = |slot| edit::from_utf16(&n.value, o.read(slot).number() as usize);
        let [caret, start, end] = [input::CURSOR_POSITION, input::SELECTION_START, input::SELECTION_END].map(at);
        let anchor = if caret == start { end } else { start };
        n.text_selection = anchor.zip(caret);
        // Qt says so only where `Accessible.multiLine` does. VoiceOver would read the whole text as one line.
        n.multi_line = cfg!(target_os = "macos") && o.is_class(&text_edit::TEXT_EDIT);
    }
}

/// The lines of a field that can be seen. `map` leads to the window, which shows `seen`.
fn lines(o: &Obj, map: Projection, mut seen: Rect) -> Vec<AccessLine> {
    let Some(page) = field::page(o).filter(|_| field::is_laid_out_as_is(o)) else { return Vec::new() };
    let mut at = Some(o.clone());
    while let Some(p) = at {
        if p.flag(i::CLIP)
            && let Some(map) = item::map(&p, None)
        {
            seen = seen.intersect(map.map_rect(item::local_rect(&p)));
        }
        at = item::parent_item(&p);
    }
    let shown = |r: Rect| r.y < seen.bottom() && seen.y < r.bottom();
    let origin = field::origin(o);
    let mut out = Vec::new();
    field::read(o, |e| {
        for row in &page.rows {
            let (x, y) = (origin.x + row.at.x, origin.y + row.at.y);
            let size = row.layout.size();
            if !shown(map.map_rect(Rect::new(x, y, size.w, size.h))) {
                continue;
            }
            let all = row.layout.lines();
            for (k, line) in all.iter().enumerate() {
                let rect = map.map_rect(Rect::new(x + line.rect.x, y + line.rect.y, line.rect.w, line.rect.h));
                if !shown(rect) {
                    continue;
                }
                let start = if k == 0 { 0 } else { line.range.start };
                let next = all.get(k + 1).map(|l| l.range.start);
                let end = next.unwrap_or(row.len);
                let scale = if line.rect.w > 0.0 { rect.w / line.rect.w } else { 1.0 };
                let text = &e.text()[row.start..];
                let mut letters = Vec::new();
                let mut from = start;
                while from < end {
                    let to = edit::next_letter(text, from).min(end);
                    let (a, b) = (row.layout.caret(from, Affinity::After), row.layout.caret(to, Affinity::Before));
                    let left = (a.x.min(b.x) - line.rect.x) * scale;
                    letters.push(((to - from).min(255) as u8, left as f32, ((a.x - b.x).abs() * scale) as f32));
                    from = to;
                }
                let stop = match text[end..].chars().next() {
                    Some(c) if next.is_none() => c.len_utf8(),
                    _ => 0,
                };
                if stop > 0 {
                    let edge = if line.right_to_left { 0.0 } else { rect.w };
                    letters.push((stop as u8, edge as f32, 0.0));
                }
                out.push(AccessLine { range: row.start + start..row.start + end + stop, rect, letters });
            }
        }
    });
    out
}

#[derive(PartialEq, Eq, Hash)]
enum Kind {
    Class(*const Class),
    Document(Atom),
}

#[derive(Default)]
struct Natures(RefCell<HashMap<Kind, &'static Nature>>);

/// For a class and those derived from it.
pub fn set_nature(e: &Engine, class: &'static Class, n: &'static Nature) {
    e.provided_or(Natures::default).0.borrow_mut().insert(Kind::Class(class), n);
}

/// For a type that is a document, and those derived from it.
pub fn set_nature_of(e: &Engine, url: &str, n: &'static Nature) {
    e.provided_or(Natures::default).0.borrow_mut().insert(Kind::Document(Atom::new(url)), n);
}

impl Natures {
    fn of(&self, o: &Obj) -> Option<&'static Nature> {
        let all = self.0.borrow();
        std::iter::successors(Some(o.ty()), |t| t.base.as_ref()).find_map(|t| match (&t.origin, &t.object) {
            (Some(at), _) if at.inline.is_none() => all.get(&Kind::Document(at.url)).copied(),
            (None, None) => all.get(&Kind::Class(t.class)).copied(),
            _ => None,
        })
    }
}

/// Of a scene.
#[derive(Default)]
pub struct State {
    asked: Cell<bool>,
    /// Something moved, came or went since the last tree.
    pub(crate) stale: Cell<bool>,
    entries: RefCell<HashMap<u64, Rc<Entry>>>,
    embedded: RefCell<Embedded>,
    tree: RefCell<Option<Rc<AccessTree>>>,
    announcement: RefCell<Option<Announcement>>,
}

/// A node, all but its place.
struct Entry {
    item: WeakObj,
    scene: WeakScene,
    nature: Option<&'static Nature>,
    node: RefCell<AccessNode>,
    /// The item that `Accessible.labelFor` names.
    label_for: Cell<Option<u64>>,
    fresh: Cell<bool>,
    describing: Cell<bool>,
    follows: RefCell<Option<Rc<Binding>>>,
    /// Still in the tree.
    met: Cell<bool>,
}

impl Entry {
    fn new(o: &Obj, scene: &Scene, nature: Option<&'static Nature>) -> Rc<Self> {
        Rc::new(Self {
            item: o.downgrade(),
            scene: scene.downgrade(),
            nature,
            node: RefCell::default(),
            label_for: Cell::default(),
            fresh: Cell::default(),
            describing: Cell::default(),
            follows: RefCell::default(),
            met: Cell::default(),
        })
    }

    /// Runs again, without `describing`, as soon as something that was read changes.
    fn follow(&self) {
        let (Some(o), Some(s)) = (self.item.upgrade(), self.scene.upgrade()) else { return };
        if !self.describing.get() {
            self.fresh.set(false);
            return touch(&s);
        }
        let n = if o == *s.content() { describe_window(&s, &o) } else { self.describe(&o) };
        *self.node.borrow_mut() = n;
    }

    fn node(self: &Rc<Self>, o: &Obj) -> AccessNode {
        if !self.fresh.replace(true) {
            self.describing.set(true);
            let known = self.follows.borrow().clone();
            if let Some(b) = known {
                b.rerun();
            } else {
                let me = Rc::downgrade(self);
                let b = Binding::effect(o, move || {
                    if let Some(me) = me.upgrade() {
                        me.follow();
                    }
                });
                *self.follows.borrow_mut() = Some(b);
            }
            self.describing.set(false);
        }
        self.node.borrow().clone()
    }

    fn describe(&self, o: &Obj) -> AccessNode {
        let said = o.attached_if(&ACCESS);
        let own_role = said.as_ref().map(|s| s.read(a::ROLE).number() as u32).filter(|r| *r != 0);
        let role = own_role.unwrap_or_else(|| self.nature.map_or(role::CLIENT, |n| (n.role)(o)));
        let is = |all: &[u32]| all.contains(&role);
        let mut n = AccessNode {
            id: o.id(),
            role,
            enabled: o.read(i::ENABLED).truthy(),
            focused: o.read(i::ACTIVE_FOCUS).truthy(),
            focusable: is(FOCUSABLE),
            checkable: is(CHECKABLE),
            editable: role == role::EDITABLE_TEXT,
            // A plain `Text` only is when it is told to be a static one.
            read_only: role == role::PROGRESS_BAR || own_role == Some(role::STATIC_TEXT),
            ..Default::default()
        };
        n.checked = n.checkable && own(o, "checked").is_some_and(|v| v.truthy());
        if role == role::EDITABLE_TEXT {
            n.value = own(o, "text").map(|v| v.to_string()).unwrap_or_default();
        }
        if is(RANGES) {
            let number = |names: &[&str]| names.iter().find_map(|name| own(o, name)).map(|v| v.number());
            n.range = Some(AccessRange {
                value: number(&["value"]),
                min: number(&["minimumValue", "from"]),
                max: number(&["maximumValue", "to"]),
                step: number(&["stepSize"]),
            });
        }
        n.focusable |=
            o.read(i::ACTIVE_FOCUS_ON_TAB).truthy() || o.read(i::FOCUS_POLICY).number() as u32 & focus::BY_TAB != 0;
        if let Some(nature) = self.nature {
            (nature.describe)(o, &mut n);
            if let Some(more) = (nature.relay)(o).and_then(|r| r.attached_if(&ACCESS)) {
                hear(&more, &mut n);
            }
        }
        if let Some(said) = &said {
            hear(said, &mut n);
        }
        self.label_for.set(said.as_ref().and_then(|s| s.read(a::LABEL_FOR).as_object()).map(|o| o.id()));
        n.focusable &= n.enabled;
        n.actions = actions(&n, said.as_ref());
        // Qt keeps this to itself for tabs and rows, which leaves no way to choose one.
        if n.enabled && self.nature.is_some_and(|n| n.press.is_some()) && !n.actions.contains(&AccessAction::Press) {
            n.actions.push(AccessAction::Press);
        }
        n
    }
}

const FOCUSABLE: &[u32] = &[
    role::MENU_ITEM,
    role::PAGE_TAB,
    role::STATIC_TEXT,
    role::EDITABLE_TEXT,
    role::BUTTON,
    role::CHECK_BOX,
    role::RADIO_BUTTON,
    role::COMBO_BOX,
    role::SPIN_BOX,
    role::SCROLL_BAR,
    role::TERMINAL,
    role::SWITCH,
];
const CHECKABLE: &[u32] = &[role::CHECK_BOX, role::RADIO_BUTTON, role::SWITCH];
const RANGES: &[u32] = &[role::SCROLL_BAR, role::PROGRESS_BAR, role::DIAL, role::SLIDER, role::SPIN_BOX];

/// A property that a document or a type gave the item.
fn own(o: &Obj, name: &str) -> Option<Value> {
    o.ty().slot(Atom::new(name)).map(|s| o.read(s)).filter(|v| !v.is_nullish())
}

fn describe_window(s: &Scene, o: &Obj) -> AccessNode {
    // Follow renames even if nothing else in the window changes.
    dux_engine::qt_api::application(s.engine()).read(dux_engine::qt_api::application::NAME);
    let title = s.owner().and_then(|w| own(&w, "title")).map(|t| t.to_string());
    AccessNode { id: o.id(), role: role::WINDOW, name: title.unwrap_or_default(), enabled: true, ..Default::default() }
}

/// What an `Accessible` object says.
fn hear(said: &Obj, n: &mut AccessNode) {
    let set = said.state::<Said>().map_or(0, |s| s.set.get());
    let has = |slot: Slot| set & 1 << slot != 0;
    let on = |slot: Slot| said.read(slot).truthy();
    for (slot, to) in [(a::NAME, &mut n.name), (a::DESCRIPTION, &mut n.description), (a::ID, &mut n.identifier)] {
        let text = said.read(slot).to_string();
        if has(slot) {
            *to = text;
        }
    }
    for (slot, to) in [
        (a::CHECKABLE, &mut n.checkable),
        (a::EDITABLE, &mut n.editable),
        (a::FOCUSABLE, &mut n.focusable),
        (a::MULTI_LINE, &mut n.multi_line),
        (a::READ_ONLY, &mut n.read_only),
        (a::SELECTED, &mut n.selected),
        (a::SELECTABLE, &mut n.selectable),
        (a::PRESSED, &mut n.pressed),
        (a::MIXED, &mut n.mixed),
        (a::DEFAULT_BUTTON, &mut n.default_button),
        (a::PASSWORD, &mut n.password),
        (a::SELECTABLE_TEXT, &mut n.selectable_text),
        (a::SEARCH, &mut n.search),
    ] {
        let now = on(slot);
        // A role that was there before leaves its states.
        if has(slot) || now {
            *to = now;
        }
    }
    n.focused |= on(a::FOCUSED);
    n.checked |= on(a::CHECKED);
    let (can, open) = (on(a::EXPANDABLE), on(a::EXPANDED));
    if can || open {
        n.expanded = Some(open);
    }
    if let Some(by) = said.read(a::LABELLED_BY).as_object() {
        n.labelled_by = Some(by.id());
    }
}

const SIGNALS: [(AccessAction, SigId, &str); 11] = [
    (AccessAction::Press, a::PRESS, "accessiblePressAction"),
    (AccessAction::Toggle, a::TOGGLE, "accessibleToggleAction"),
    (AccessAction::Increase, a::INCREASE, "accessibleIncreaseAction"),
    (AccessAction::Decrease, a::DECREASE, "accessibleDecreaseAction"),
    (AccessAction::Show, a::SHOW, "accessibleShowOnScreenAction"),
    (AccessAction::ScrollUp, a::SCROLL_UP, "accessibleScrollUpAction"),
    (AccessAction::ScrollDown, a::SCROLL_DOWN, "accessibleScrollDownAction"),
    (AccessAction::ScrollLeft, a::SCROLL_LEFT, "accessibleScrollLeftAction"),
    (AccessAction::ScrollRight, a::SCROLL_RIGHT, "accessibleScrollRightAction"),
    (AccessAction::PreviousPage, a::PREVIOUS_PAGE, "accessiblePreviousPageAction"),
    (AccessAction::NextPage, a::NEXT_PAGE, "accessibleNextPageAction"),
];

fn actions(n: &AccessNode, said: Option<&Obj>) -> Vec<AccessAction> {
    let mut all = match n.role {
        role::BUTTON | role::LINK | role::MENU_ITEM => vec![AccessAction::Press],
        r if CHECKABLE.contains(&r) => vec![AccessAction::Toggle, AccessAction::Press],
        role::SLIDER | role::SPIN_BOX | role::SCROLL_BAR => vec![AccessAction::Increase, AccessAction::Decrease],
        _ => Vec::new(),
    };
    if n.focusable {
        all.push(AccessAction::Focus);
    }
    if let Some(said) = said {
        for (action, signal, _) in SIGNALS {
            if said.is_listened(signal) && !all.contains(&action) {
                all.push(action);
            }
        }
    }
    let number = n.role != role::PROGRESS_BAR && n.range.is_some_and(|r| r.value.is_some());
    if n.enabled && (number || n.role == role::EDITABLE_TEXT && !n.read_only) {
        all.push(AccessAction::SetValue(String::new()));
    }
    all
}

/// The tree, kept up from now on.
pub fn ask(s: &Scene) -> Rc<AccessTree> {
    let state = &s.0.access;
    state.asked.set(true);
    state.stale.set(false);
    let tree = Rc::new(build(s));
    *state.tree.borrow_mut() = Some(tree.clone());
    tree
}

/// Release both the snapshots and their property subscriptions.
pub fn stop(s: &Scene) {
    let state = &s.0.access;
    state.asked.set(false);
    state.entries.take();
    state.embedded.take();
    state.tree.take();
    state.announcement.take();
}

/// With each frame.
pub(crate) fn update(s: &Scene) {
    let state = &s.0.access;
    if !state.asked.get() || !state.stale.replace(false) {
        return;
    }
    let tree = build(s);
    if state.tree.borrow().as_deref() != Some(&tree) {
        let tree = Rc::new(tree);
        *state.tree.borrow_mut() = Some(tree.clone());
        s.client().set_accessibility(tree);
    }
}

/// Something changed that isn't drawn.
fn touch(s: &Scene) {
    let state = &s.0.access;
    if state.asked.get() {
        state.stale.set(true);
        s.client().request_frame();
    }
}

/// What `Accessible` says of an item changed.
fn refresh(o: &Obj) {
    let Some(s) = scene::of(o).filter(|s| s.0.access.asked.get()) else { return };
    if let Some(e) = s.0.access.entries.borrow().get(&o.id()) {
        e.fresh.set(false);
    }
    touch(&s);
}

#[derive(Default)]
struct Embedded {
    ids: HashMap<(u64, u64), u64>,
    targets: HashMap<u64, (WeakObj, u64)>,
}

struct Walk<'a> {
    embedded: Embedded,
    scene: &'a Scene,
    natures: Rc<Natures>,
    window: Rect,
    tree: AccessTree,
    labels: Vec<(u64, u64)>,
    /// What waits for its turn, with its parent and from there to the window.
    above: Vec<(Obj, Obj, Projection)>,
}

fn build(s: &Scene) -> AccessTree {
    let state = &s.0.access;
    let size = s.size();
    let mut w = Walk {
        embedded: Embedded::default(),
        scene: s,
        natures: s.engine().provided_or(Natures::default),
        window: Rect::new(0.0, 0.0, size.w, size.h),
        tree: AccessTree {
            application_name: dux_engine::qt_api::application(s.engine())
                .string(dux_engine::qt_api::application::NAME)
                .to_string(),
            announcement: state.announcement.borrow().clone(),
            ..Default::default()
        },
        labels: Vec::new(),
        above: Vec::new(),
    };
    state.entries.borrow().values().for_each(|e| e.met.set(false));
    let content = s.content();
    w.add(content, None, None, w.window);
    if content.flag(i::VISIBLE) {
        w.children(content, content.id(), Projection::default());
        // One popup may hold another.
        while !w.above.is_empty() {
            for (o, parent, map) in std::mem::take(&mut w.above) {
                w.one(&o, &parent, content.id(), map, w.natures.clone().of(&o));
            }
        }
    }
    let gone: Vec<_> = {
        let mut all = state.entries.borrow_mut();
        let ids: Vec<u64> = all.iter().filter(|(_, e)| !e.met.get()).map(|(id, _)| *id).collect();
        ids.iter().filter_map(|id| all.remove(id)).collect()
    };
    drop(gone);
    let Walk { mut tree, labels, embedded, .. } = w;
    let there = |id: u64| state.entries.borrow().contains_key(&id);
    for n in &mut tree.nodes {
        if embedded.targets.contains_key(&n.id) {
            continue;
        }
        n.labelled_by =
            n.labelled_by.or_else(|| labels.iter().find(|l| l.1 == n.id).map(|l| l.0)).filter(|b| there(*b));
    }
    if tree.focus.is_none() {
        tree.focus = s.focus_item().map(|o| o.id()).filter(|id| *id != content.id() && there(*id));
    }
    state.embedded.replace(embedded);
    tree
}

impl Walk<'_> {
    fn add(&mut self, o: &Obj, parent: Option<u64>, nature: Option<&'static Nature>, rect: Rect) {
        let entry = {
            let mut all = self.scene.0.access.entries.borrow_mut();
            all.entry(o.id()).or_insert_with(|| Entry::new(o, self.scene, nature)).clone()
        };
        entry.met.set(true);
        let mut n = entry.node(o);
        (n.parent, n.rect, n.offscreen) = (parent, rect, !meets(rect, self.window));
        self.labels.extend(entry.label_for.get().map(|to| (n.id, to)));
        self.tree.nodes.push(n);
    }

    fn children(&mut self, o: &Obj, parent: u64, to_window: Projection) {
        for c in item::children(o) {
            if !c.flag(i::VISIBLE) || c.num(i::OPACITY) <= 0.0 {
                continue;
            }
            let nature = self.natures.of(&c);
            if nature.is_some_and(|n| n.above) {
                self.above.push((c, o.clone(), to_window));
            } else {
                self.one(&c, o, parent, to_window, nature);
            }
        }
    }

    /// An item and what is in it, below the node `above`.
    fn one(&mut self, o: &Obj, parent: &Obj, above: u64, to_window: Projection, nature: Option<&'static Nature>) {
        let map = to_window.then_inner(item::to_parent(o));
        let said = o.attached_if(&ACCESS);
        let ignored = said.as_ref().is_some_and(|s| s.flag(a::IGNORED));
        let mut within = above;
        if !ignored && (said.is_some() || nature.is_some_and(|n| n.implicit)) {
            within = o.id();
            self.add(o, Some(above), nature, bounds(o, parent, map));
            if cfg!(target_os = "macos")
                && let Some(n) = self.tree.nodes.last_mut().filter(|n| n.text_selection.is_some() && !n.offscreen)
            {
                n.lines = lines(o, map, self.window);
            }
        }
        if let Some(tree) = item::visual(o).and_then(|v| v.accessibility(o)) {
            self.graft(o, within, map, tree);
        }
        self.children(o, within, map);
    }

    fn graft(&mut self, o: &Obj, parent: u64, map: Projection, tree: AccessTree) {
        let old = self.scene.0.access.embedded.borrow();
        for n in &tree.nodes {
            let key = (o.id(), n.id);
            let id = old.ids.get(&key).copied().unwrap_or_else(|| o.engine().next_id());
            self.embedded.ids.insert(key, id);
            if n.enabled {
                self.embedded.targets.insert(id, (o.downgrade(), n.id));
            }
        }
        let id = |local| self.embedded.ids.get(&(o.id(), local)).copied();
        let focused = self.scene.focus_item().as_ref() == Some(o);
        if focused {
            self.tree.focus = tree.focus.and_then(id);
        }
        for mut n in tree.nodes {
            n.id = id(n.id).unwrap();
            n.parent = Some(n.parent.and_then(id).unwrap_or(parent));
            n.labelled_by = n.labelled_by.and_then(id);
            n.rect = map.map_rect(n.rect);
            for line in &mut n.lines {
                let width = line.rect.w;
                line.rect = map.map_rect(line.rect);
                if width <= 0.0 {
                    continue;
                }
                let scale = (line.rect.w / width) as f32;
                for (_, left, advance) in &mut line.letters {
                    *left *= scale;
                    *advance *= scale;
                }
            }
            n.offscreen |= !meets(n.rect, self.window);
            n.enabled &= o.flag(i::ENABLED);
            n.focused &= focused;
            self.tree.nodes.push(n);
        }
    }
}

/// In whole pixels of the window. An item without a size has its implicit one, or else its parent's.
fn bounds(o: &Obj, parent: &Obj, map: Projection) -> Rect {
    let sizes = [(o, i::WIDTH, i::HEIGHT), (o, i::IMPLICIT_WIDTH, i::IMPLICIT_HEIGHT), (parent, i::WIDTH, i::HEIGHT)];
    let all = sizes.map(|(o, w, h)| (o.num(w), o.num(h)));
    let (w, h) = all.into_iter().find(|(w, h)| *w > 0.0 && *h > 0.0).unwrap_or_default();
    let r = map.map_rect(Rect::new(0.0, 0.0, w, h));
    Rect::new(r.x.round(), r.y.round(), r.w.round(), r.h.round())
}

fn meets(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// Carries out what was asked of a node: a handler of `Accessible` gets it, or else the item's own function, or its
/// type.
pub fn act(s: &Scene, node: u64, action: &AccessAction) {
    let target = s.0.access.embedded.borrow().targets.get(&node).cloned();
    if let Some((item, local)) = target {
        let Some(o) = item.upgrade() else { return };
        if !o.flag(i::VISIBLE) || !o.flag(i::ENABLED) || !scene::of(&o).is_some_and(|own| own.content() == s.content())
        {
            return;
        }
        if let Some(visual) = item::visual(&o) {
            visual.access_action(&o, local, action);
        }
        return;
    }
    let Some(entry) = s.0.access.entries.borrow().get(&node).cloned() else { return };
    let Some(o) = entry.item.upgrade().filter(|o| o != s.content()) else { return };
    if let Some((_, signal, function)) = SIGNALS.iter().find(|(a, ..)| a == action) {
        if let Some(said) = o.attached_if(&ACCESS)
            && said.is_listened(*signal)
        {
            return said.emit(*signal, &[]);
        }
        if let Some(Member::Method(_)) = o.member(Atom::new(function)) {
            if let Some(Err(e)) = s.engine().invoke(&o, function, &[]) {
                s.engine().warn(&e);
            }
            return;
        }
    }
    let n = entry.node(&o);
    if !n.enabled {
        return;
    }
    let slot = |name: &str| o.ty().slot(Atom::new(name));
    match action {
        AccessAction::Press | AccessAction::Toggle => {
            if let Some(press) = entry.nature.and_then(|n| n.press) {
                press(&o);
            } else if CHECKABLE.contains(&n.role)
                && let Some(checked) = slot("checked")
            {
                o.set(checked, !o.flag(checked));
            }
        }
        AccessAction::Increase | AccessAction::Decrease => {
            let by = if *action == AccessAction::Increase { 1.0 } else { -1.0 };
            if let Some(step) = entry.nature.and_then(|n| n.step) {
                step(&o, by);
            } else if let Some(AccessRange { value: Some(v), min, max, step: Some(step) }) = n.range
                && let Some(value) = slot("value")
            {
                let to = (v + by * step).min(max.unwrap_or(f64::INFINITY)).max(min.unwrap_or(f64::NEG_INFINITY));
                o.set(value, to);
            }
        }
        AccessAction::Focus if n.focusable => focus::force(&o, focus::OTHER),
        AccessAction::Show => show(&o),
        AccessAction::SetValue(to) if n.range.is_some() => {
            let Ok(to) = to.trim().parse::<f64>() else { return };
            if let Some(set) = entry.nature.and_then(|n| n.set_value) {
                set(&o, to);
            } else if let Some(value) = slot("value") {
                o.set(value, to);
            }
        }
        AccessAction::SetValue(to) if n.role == role::EDITABLE_TEXT && !n.read_only => {
            if let Some(text) = slot("text") {
                o.set(text, to.as_str());
                if !o.is_destroyed() && o.is_class(&text_edit::TEXT_EDIT) {
                    let end = field::read(&o, |e| e.text().len());
                    field::select(&o, end, end);
                }
            }
        }
        AccessAction::Edit(change) if n.role == role::EDITABLE_TEXT && !n.password && o.is_class(&field::FIELD) => {
            edit_range(&o, change);
        }
        AccessAction::Select(from, to) if n.text_selection.is_some() => {
            let [from, to] = [from, to].map(|at| edit::to_utf16(&n.value, (*at).min(n.value.len())) as f64);
            if let Some(Err(e)) = s.engine().invoke(&o, "select", &[from.into(), to.into()]) {
                s.engine().warn(&e);
            }
        }
        _ => {}
    }
}

/// Clipboard and field state live on the UI thread. The reader may
/// have sent several edits since its last snapshot.
fn edit_range(o: &Obj, change: &dux_scene::AccessEdit) {
    use dux_scene::{AccessEdit::*, ClipboardKind};
    let (a, b) = match *change {
        Insert(at, _) | Paste(at) => (at, at),
        Copy(a, b) | Cut(a, b) | Delete(a, b) => (a, b),
        Replace(_) => (0, 0),
    };
    if a > b
        || o.flag(field::field::READ_ONLY) && !matches!(change, Copy(..))
        || o.is_class(&text_input::TEXT_INPUT) && text_input::is_password(o)
    {
        return;
    }
    if let Replace(text) = change {
        field::state(o).drop_preedit();
        let changed = field::enter(o, text, edit::How::Single);
        return field::publish(o, changed);
    }
    let locate = || field::read(o, |e| Some(e.from_utf16(a)?..e.from_utf16(b)?));
    let clipboard = || field::clipboard(o, ClipboardKind::Clipboard);
    if matches!(change, Copy(..) | Cut(..)) {
        let Some(c) = clipboard() else { return };
        let Some(range) = locate() else { return };
        let copied = field::read(o, |e| e.text()[range].to_owned());
        c.set_text(&copied);
        field::copied(o);
        if matches!(change, Copy(..)) || o.is_destroyed() {
            return;
        }
    }
    let pasted;
    let text = match change {
        Insert(_, s) => s.as_str(),
        Paste(_) => {
            let Some(c) = clipboard() else { return };
            pasted = c.text();
            &pasted
        }
        _ => "",
    };
    // Setting the clipboard may have fired a QML handler.
    if o.is_destroyed() || o.flag(field::field::READ_ONLY) || text_input::is_password(o) {
        return;
    }
    let Some(range) = locate() else { return };
    let changed = field::replace(o, range, text, edit::How::Single, true);
    field::publish(o, changed);
}

/// Moves what the item lies in until it can be seen. Qt leaves that to `Accessible.onShowOnScreenAction`.
fn show(o: &Obj) {
    let mut at = item::parent_item(o);
    while let Some(p) = at {
        at = item::parent_item(&p);
        if !p.is_class(&flickable::FLICKABLE) {
            continue;
        }
        let Some(map) = item::map(o, Some(&p)) else { continue };
        let r = map.map_rect(item::local_rect(o));
        // The end that is out, but the start of what doesn't fit.
        let by = |from: f64, to: f64, room: f64| if from < 0.0 { from } else { (to - room).clamp(0.0, from) };
        let d = Point::new(by(r.x, r.right(), p.num(i::WIDTH)), by(r.y, r.bottom(), p.num(i::HEIGHT)));
        for (slot, d) in [(f::CONTENT_X, d.x), (f::CONTENT_Y, d.y)] {
            if d != 0.0 {
                flickable::stop(&p);
                p.set(slot, p.num(slot) + d);
            }
        }
    }
}

/// Of an `Accessible` object: what was set, by slot, whatever it was set to.
#[derive(Default)]
pub struct Said {
    set: Cell<u32>,
}

impl Said {
    fn refresh(o: &Obj) {
        if let Some(item) = o.parent().filter(item::is_item) {
            refresh(&item);
        }
    }
}

impl Native for Said {
    fn complete(&self, o: &Obj) {
        let Some(on) = o.parent() else { return };
        if !item::is_item(&on) && !on.ty().class.is_named("Action") {
            on.warn("Accessible attached property must be attached to an object deriving from Item or Action");
        }
        Self::refresh(o);
    }

    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        self.set.set(self.set.get() | 1 << slot);
        if o.get(slot).same(&v) {
            // Said now, if with the same value.
            Self::refresh(o);
            return None;
        }
        Some(v)
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        o.set(slot, "");
        self.set.set(self.set.get() & !(1 << slot));
        true
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == a::ROLE {
            let role = o.num(slot) as u32;
            let states = [
                (a::FOCUSABLE, FOCUSABLE.contains(&role)),
                (a::CHECKABLE, CHECKABLE.contains(&role)),
                (a::EDITABLE, role == role::EDITABLE_TEXT),
                (a::READ_ONLY, matches!(role, role::STATIC_TEXT | role::PROGRESS_BAR)),
            ];
            for (state, _) in states.iter().filter(|(s, on)| *on && self.set.get() & 1 << s == 0 && !o.flag(*s)) {
                o.set_quiet(*state, true);
                o.announce(*state);
            }
        }
        Self::refresh(o);
    }

    fn listened(&self, o: &Obj, _: SigId, _: bool) {
        Self::refresh(o);
    }
}

/// `Accessible.announce(message, politeness)`.
pub(crate) fn announce(o: &Obj, args: &[Value]) -> Result<Value, Error> {
    let Some(message) = args.first() else { return Err(Error::new("Insufficient arguments")) };
    if let Some(s) = o.parent().filter(item::is_item).and_then(|o| scene::of(&o))
        && s.0.access.asked.get()
    {
        let id = s.engine().next_id();
        let assertive = args.get(1).is_some_and(|p| p.number() == 1.0);
        *s.0.access.announcement.borrow_mut() = Some(Announcement { id, message: message.to_string(), assertive });
        touch(&s);
    }
    Ok(Value::Undefined)
}

/// The words of a rich text.
pub(crate) fn plain(html: &str) -> String {
    let blocks = crate::rich::html(html, &FontSpec::default(), Color::BLACK).blocks;
    // A `<br>` is a line's end within its block.
    blocks.iter().map(|b| b.text.replace('\u{2028}', "\n")).collect::<Vec<_>>().join("\n")
}

pub(crate) fn register(e: &Engine) {
    set_nature(e, &text::TEXT, &TEXT);
    set_nature(e, &text_input::TEXT_INPUT, &FIELD);
    set_nature(e, &text_edit::TEXT_EDIT, &FIELD);
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_scene::Size;
    use std::time::Instant;

    #[derive(Default)]
    struct Heard(RefCell<Vec<Rc<AccessTree>>>);
    impl scene::Client for Heard {
        fn set_accessibility(&self, tree: Rc<AccessTree>) {
            self.0.borrow_mut().push(tree);
        }
    }

    const PAGE: &str = r#"
        import QtQuick
        Window {
            visible: true
            Item { id: a; objectName: "a"; width: 10; height: 10; Accessible.name: "one"; Accessible.role: Accessible.Button }
            Rectangle { objectName: "drawn"; width: 10; height: 10 }
            TextInput { objectName: "fixed"; readOnly: true; text: "kept"; width: 50; height: 10 }
            TextInput { objectName: "off"; enabled: false; text: "kept"; width: 50; height: 10 }
            Flickable {
                objectName: "list"; width: 50; height: 50; contentHeight: 500
                Item { y: 300; width: 20; height: 10; Accessible.name: "far" }
            }
        }"#;

    fn scene() -> (crate::fixture::Root, Scene, Rc<Heard>) {
        let w = crate::fixture::create(PAGE);
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(Size::new(200.0, 100.0));
        let heard = Rc::new(Heard::default());
        s.set_client(heard.clone());
        s.frame(Instant::now());
        (w, s, heard)
    }

    fn child(s: &Scene, name: &str) -> Obj {
        item::children(s.content())
            .into_iter()
            .find(|o| &*o.string(dux_engine::builtin::qt_object::OBJECT_NAME) == name)
            .unwrap()
    }

    struct Embedded(bool);

    impl item::Visual for Embedded {
        fn accessibility(&self, _: &Obj) -> Option<AccessTree> {
            let node = AccessNode {
                id: 1,
                name: "embedded".into(),
                enabled: self.0,
                rect: Rect::new(0.0, 0.0, 10.0, 10.0),
                lines: vec![AccessLine {
                    range: 0..1,
                    rect: Rect::new(1.0, 2.0, 4.0, 3.0),
                    letters: vec![(1, 1.0, 2.0)],
                }],
                ..Default::default()
            };
            Some(AccessTree { nodes: vec![node], ..Default::default() })
        }

        fn access_action(&self, o: &Obj, id: u64, _: &AccessAction) {
            assert_eq!(id, 1);
            o.set(i::X, 42.0);
        }
    }

    #[test]
    fn embedded_lines_use_window_coordinates() {
        let (_w, s, _) = scene();
        let host = child(&s, "a");
        host.set(i::X, 10.25);
        host.set(i::SCALE, 2.0);
        item::set_visual(&host, &Embedded(true));
        let tree = ask(&s);
        let line = &tree.nodes.iter().find(|n| n.name == "embedded").unwrap().lines[0];
        assert_eq!(line.rect, Rect::new(7.25, -1.0, 8.0, 6.0));
        assert_eq!(line.letters, [(1, 2.0, 4.0)]);
    }

    #[test]
    fn disabled_embedded_nodes_keep_their_ids_but_ignore_actions() {
        let (_w, s, _) = scene();
        let host = child(&s, "a");
        let embedded = || ask(&s).nodes.iter().find(|n| n.name == "embedded").unwrap().id;
        item::set_visual(&host, &Embedded(false));
        let id = embedded();
        act(&s, id, &AccessAction::Press);
        assert_eq!(host.num(i::X), 0.0);
        item::set_visual(&host, &Embedded(true));
        assert_eq!(embedded(), id);
        act(&s, id, &AccessAction::Press);
        assert_eq!(host.num(i::X), 42.0);
    }

    #[test]
    fn follows_only_when_asked() {
        let (_w, s, heard) = scene();
        let a = child(&s, "a");
        let name = |to: &str| {
            a.attached(&ACCESS).set(a::NAME, to);
            s.frame(Instant::now());
        };
        name("two");
        assert!(heard.0.borrow().is_empty() && s.0.access.entries.borrow().is_empty());
        assert_eq!(ask(&s).nodes[1].name, "two");
        name("three");
        assert_eq!(heard.0.take().last().unwrap().nodes[1].name, "three");
        // Drawn anew, but the same to who listens.
        child(&s, "drawn").set(crate::rectangle::rect::COLOR, Value::Color(Color::BLACK));
        s.frame(Instant::now());
        assert!(heard.0.borrow().is_empty());
        a.destroy();
        s.frame(Instant::now());
        assert!(heard.0.take()[0].nodes.iter().all(|n| n.name != "three"));
    }

    #[test]
    fn stops_following_and_can_be_asked_again() {
        let (_w, s, heard) = scene();
        let a = child(&s, "a");
        ask(&s);
        let entry = Rc::downgrade(&s.0.access.entries.borrow()[&a.id()]);
        stop(&s);
        assert!(entry.upgrade().is_none());
        assert!(s.0.access.tree.borrow().is_none());
        let said = a.attached(&ACCESS);
        announce(&said, &[Value::str("stale")]).unwrap();
        said.set(a::NAME, "new");
        s.frame(Instant::now());
        assert!(heard.0.borrow().is_empty());
        let current = ask(&s);
        assert!(current.announcement.is_none());
        assert_eq!(current.nodes[1].name, "new");
    }

    #[test]
    fn announces() {
        let (_w, s, heard) = scene();
        let said = child(&s, "a").attached(&ACCESS);
        ask(&s);
        for _ in 0..2 {
            announce(&said, &[Value::str("Saved"), 1.into()]).unwrap();
            s.frame(Instant::now());
        }
        let all: Vec<_> = heard.0.take().iter().map(|t| t.announcement.clone().unwrap()).collect();
        assert!(all.len() == 2 && all[0].id != all[1].id);
        assert!(all.iter().all(|a| a.message == "Saved" && a.assertive));
    }

    #[test]
    fn leaves_alone_what_cannot_be_edited() {
        let (_w, s, _) = scene();
        ask(&s);
        for name in ["fixed", "off"] {
            let o = child(&s, name);
            act(&s, o.id(), &AccessAction::SetValue("new".into()));
            act(&s, o.id(), &AccessAction::Edit(dux_scene::AccessEdit::Delete(0, 3)));
            assert_eq!(&*o.string(field::field::TEXT), "kept");
        }
    }

    #[test]
    fn a_field_tells_its_caret_and_selection() {
        let (_w, s, heard) = scene();
        let o = child(&s, "fixed");
        o.set(field::field::TEXT, "\u{e4}bc");
        let told = |tree: &AccessTree| tree.nodes.iter().find(|n| n.id == o.id()).unwrap().text_selection;
        ask(&s);
        for (method, args, want) in [
            ("select", vec![1.into(), 3.into()], (2, 4)),
            ("select", vec![3.into(), 1.into()], (4, 2)),
            ("deselect", vec![], (2, 2)),
        ] {
            o.engine().invoke(&o, method, &args).unwrap().unwrap();
            s.frame(Instant::now());
            assert_eq!(told(heard.0.take().last().unwrap()), Some(want));
        }
    }

    #[test]
    fn replaces_what_is_selected_by_then() {
        let (_w, s, _) = scene();
        ask(&s);
        let o = child(&s, "fixed");
        let to = |text: &str| act(&s, o.id(), &AccessAction::Edit(dux_scene::AccessEdit::Replace(text.into())));
        act(&s, o.id(), &AccessAction::Select(1, 3));
        to("no");
        assert_eq!(&*o.string(field::field::TEXT), "kept");
        o.set(field::field::READ_ONLY, false);
        act(&s, o.id(), &AccessAction::Select(1, 3));
        to("\u{e4}");
        assert_eq!(&*o.string(field::field::TEXT), "k\u{e4}t");
        assert_eq!(field::read(&o, |e| (e.cursor(), e.selection())), (3, 3..3));
        act(&s, o.id(), &AccessAction::Select(0, 3));
        to("");
        assert_eq!(&*o.string(field::field::TEXT), "t");
    }

    #[test]
    fn scrolls_into_view() {
        let (_w, s, _) = scene();
        let tree = ask(&s);
        let far = tree.nodes.iter().find(|n| n.name == "far").unwrap();
        assert!(far.offscreen);
        act(&s, far.id, &AccessAction::Show);
        assert_eq!(child(&s, "list").num(f::CONTENT_Y), 260.0);
        act(&s, far.id, &AccessAction::Show);
        assert_eq!(child(&s, "list").num(f::CONTENT_Y), 260.0);
    }
}
