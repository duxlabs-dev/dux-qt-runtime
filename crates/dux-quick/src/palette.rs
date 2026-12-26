//! `Palette`, and the ones items and windows have. An item's has the colors set for it, then those set for the items
//! around it and their window, then Qt's own. It reads the group the item is in: disabled, or as active as its window.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::{Engine, Error, Native, Obj, Slot, Value, binding::Binding, class, qt_api};
use dux_scene::Color;

use crate::item::{self, item as i};
use crate::scene;
use crate::window::{WINDOW, window as w};

class! {
    pub SYSTEM "SystemPalette":dux_engine::builtin::QT_OBJECT,mod system{
        state: |_|Rc::new(System::default());
        tells: true;
        props {
            GROUP "colorGroup":Ty::Enum("ColorGroup");
            WINDOW "window": Ty::Color, flag::READONLY;
            WINDOW_TEXT "windowText": Ty::Color, flag::READONLY;
            BASE "base": Ty::Color, flag::READONLY;
            TEXT "text": Ty::Color, flag::READONLY;
            ALTERNATE_BASE "alternateBase": Ty::Color, flag::READONLY;
            BUTTON "button": Ty::Color, flag::READONLY;
            BUTTON_TEXT "buttonText": Ty::Color, flag::READONLY;
            LIGHT "light": Ty::Color, flag::READONLY;
            MIDLIGHT "midlight": Ty::Color, flag::READONLY;
            DARK "dark": Ty::Color, flag::READONLY;
            MID "mid": Ty::Color, flag::READONLY;
            SHADOW "shadow": Ty::Color, flag::READONLY;
            HIGHLIGHT "highlight": Ty::Color, flag::READONLY;
            HIGHLIGHTED_TEXT "highlightedText": Ty::Color, flag::READONLY;
            PLACEHOLDER_TEXT "placeholderText": Ty::Color, flag::READONLY;
            ACCENT "accent": Ty::Color, flag::READONLY;
        }
        signals { CHANGED "paletteChanged"; }
        enums { "ColorGroup" {Active=0,Disabled=1,Inactive=2} }
    }
}
class! {
    pub GROUP "ColorGroup":dux_engine::builtin::QT_OBJECT,mod group{
        state: |_| Rc::new(Group::default());
        props {
            ALTERNATE_BASE "alternateBase": Ty::Color, flag::RESET | flag::COMPUTED;
            BASE "base": Ty::Color, flag::RESET | flag::COMPUTED;
            BRIGHT_TEXT "brightText": Ty::Color, flag::RESET | flag::COMPUTED;
            BUTTON "button": Ty::Color, flag::RESET | flag::COMPUTED;
            BUTTON_TEXT "buttonText": Ty::Color, flag::RESET | flag::COMPUTED;
            DARK "dark": Ty::Color, flag::RESET | flag::COMPUTED;
            HIGHLIGHT "highlight": Ty::Color, flag::RESET | flag::COMPUTED;
            HIGHLIGHTED_TEXT "highlightedText": Ty::Color, flag::RESET | flag::COMPUTED;
            LIGHT "light": Ty::Color, flag::RESET | flag::COMPUTED;
            LINK "link": Ty::Color, flag::RESET | flag::COMPUTED;
            LINK_VISITED "linkVisited": Ty::Color, flag::RESET | flag::COMPUTED;
            MID "mid": Ty::Color, flag::RESET | flag::COMPUTED;
            MIDLIGHT "midlight": Ty::Color, flag::RESET | flag::COMPUTED;
            SHADOW "shadow": Ty::Color, flag::RESET | flag::COMPUTED;
            TEXT "text": Ty::Color, flag::RESET | flag::COMPUTED;
            TOOL_TIP_BASE "toolTipBase": Ty::Color, flag::RESET | flag::COMPUTED;
            TOOL_TIP_TEXT "toolTipText": Ty::Color, flag::RESET | flag::COMPUTED;
            WINDOW "window": Ty::Color, flag::RESET | flag::COMPUTED;
            WINDOW_TEXT "windowText": Ty::Color, flag::RESET | flag::COMPUTED;
            PLACEHOLDER_TEXT "placeholderText": Ty::Color, flag::RESET | flag::COMPUTED;
            ACCENT "accent": Ty::Color, flag::RESET | flag::COMPUTED;
        }
        signals { CHANGED "changed"; }
    }
}
class! {
    pub PALETTE "Palette": GROUP, mod palette {
        state: |_| Rc::new(Palette::default());
        props {
            ACTIVE "active": Ty::Group(&GROUP), flag::RESET | flag::FINAL;
            INACTIVE "inactive": Ty::Group(&GROUP), flag::RESET | flag::FINAL;
            DISABLED "disabled": Ty::Group(&GROUP), flag::RESET | flag::FINAL;
        }
    }
}
// Platforms currently expose the scheme, not each OS brush. Supply dark
// fallbacks only for roles that neither the item nor an ancestor chose.
fn color(s: Slot, disabled: bool, dark: bool) -> Color {
    let rgb = if dark {
        match s {
            group::WINDOW | group::TOOL_TIP_BASE => 0x2b2b2b,
            group::BASE if !disabled => 0x1e1e1e,
            group::BASE | group::ALTERNATE_BASE => 0x303030,
            group::BUTTON => 0x404040,
            group::LIGHT => 0x666666,
            group::MIDLIGHT => 0x555555,
            group::MID => 0x484848,
            group::DARK => 0x222222,
            group::SHADOW => 0x101010,
            group::HIGHLIGHT | group::ACCENT if !disabled => 0x0066cc,
            group::HIGHLIGHT | group::ACCENT => 0x505050,
            group::LINK => 0x75baff,
            group::LINK_VISITED => 0xc39cff,
            group::HIGHLIGHTED_TEXT | group::BRIGHT_TEXT => 0xffffff,
            _ if disabled => 0x999999,
            _ => 0xf2f2f2,
        }
    } else {
        match s {
            group::ALTERNATE_BASE => 0xf7f7f7,
            group::BASE if !disabled => 0xffffff,
            group::BASE | group::BUTTON | group::WINDOW => 0xefefef,
            group::BRIGHT_TEXT | group::HIGHLIGHTED_TEXT | group::LIGHT => 0xffffff,
            group::BUTTON_TEXT | group::TEXT | group::WINDOW_TEXT | group::DARK if disabled => 0xbebebe,
            group::DARK => 0x9f9f9f,
            group::HIGHLIGHT | group::ACCENT if !disabled => 0x308cc6,
            group::HIGHLIGHT | group::ACCENT => 0x919191,
            group::LINK => 0x0000ff,
            group::LINK_VISITED => 0xff00ff,
            group::MID => 0xb8b8b8,
            group::MIDLIGHT => 0xcacaca,
            group::SHADOW if disabled => 0xb1b1b1,
            group::SHADOW => 0x767676,
            group::TOOL_TIP_BASE => 0xffffdc,
            _ => 0,
        }
    };
    let alpha = if s == group::PLACEHOLDER_TEXT { 128 } else { 255 };
    Color::from_argb(rgb | alpha << 24)
}
const SYSTEM_ROLES: &[Slot] = &[
    group::WINDOW,
    group::WINDOW_TEXT,
    group::BASE,
    group::TEXT,
    group::ALTERNATE_BASE,
    group::BUTTON,
    group::BUTTON_TEXT,
    group::LIGHT,
    group::MIDLIGHT,
    group::DARK,
    group::MID,
    group::SHADOW,
    group::HIGHLIGHT,
    group::HIGHLIGHTED_TEXT,
    group::PLACEHOLDER_TEXT,
    group::ACCENT,
];
fn observe_scheme(o: &Obj, apply: impl Fn(&Obj, bool) + 'static) -> Rc<Binding> {
    let weak = o.downgrade();
    Binding::effect(o, move || {
        if let Some(o) = weak.upgrade() {
            let dark = qt_api::style_hints(o.engine()).read(qt_api::hints::COLOR_SCHEME).number() == 2.;
            o.engine().untracked(|| apply(&o, dark));
        }
    })
}

#[derive(Default)]
struct System {
    scheme: std::cell::OnceCell<Rc<Binding>>,
    dark: Cell<bool>,
}
impl Native for System {
    fn begin(&self, o: &Obj) {
        self.scheme.get_or_init(|| {
            observe_scheme(o, |o, dark| {
                let s = o.state::<System>().unwrap();
                s.dark.set(dark);
                s.changed(o, system::GROUP, &Value::Undefined);
                s.announced(o, system::GROUP);
            })
        });
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s != system::GROUP {
            return;
        }
        let disabled = o.num(s) == 1.;
        let colors: Vec<_> = SYSTEM_ROLES
            .iter()
            .enumerate()
            .map(|(i, &r)| (system::WINDOW + i, Value::Color(color(r, disabled, self.dark.get()))))
            .collect();
        o.set_together(&colors);
    }
    fn announced(&self, o: &Obj, s: Slot) {
        if s == system::GROUP {
            o.emit(system::CHANGED, &[]);
        }
    }
}
const GROUPS: [Slot; 3] = [palette::ACTIVE, palette::INACTIVE, palette::DISABLED];
const ACTIVE: usize = 0;
const INACTIVE: usize = 1;
const DISABLED: usize = 2;
const ROLES: std::ops::RangeInclusive<Slot> = group::ALTERNATE_BASE..=group::ACCENT;

/// The colors someone set, of each group.
#[derive(Clone, Debug, Default, PartialEq)]
struct Colors([Vec<(Slot, Color)>; 3]);

impl Colors {
    fn get(&self, group: usize, role: Slot) -> Option<Color> {
        self.0[group].iter().find(|(r, _)| *r == role).map(|(_, c)| *c)
    }

    fn set(&mut self, group: usize, role: Slot, c: Option<Color>) {
        self.0[group].retain(|(r, _)| *r != role);
        self.0[group].extend(c.map(|c| (role, c)));
    }

    fn over(&self, below: &Self) -> Self {
        let mut all = below.clone();
        for (group, colors) in self.0.iter().enumerate() {
            colors.iter().for_each(|(role, c)| all.set(group, *role, Some(*c)));
        }
        all
    }
}

/// The colors that an item has from its style when nobody chose others: by role, and whether it is disabled.
pub type Theme = fn(&str, bool) -> Option<Color>;

/// Asks for the theme of an item.
pub struct Themes(pub fn(&Obj) -> Option<Theme>);

#[derive(Default)]
struct Palette {
    theme: Cell<Option<Theme>>,
    scheme: std::cell::OnceCell<Rc<Binding>>,
    dark: Cell<bool>,
    own: RefCell<Rc<Colors>>,
    /// With those of the items around.
    all: RefCell<Rc<Colors>>,
    group: Cell<usize>,
}

impl Palette {
    fn color(&self, group: usize, role: Slot) -> Color {
        self.shown(&self.all.borrow(), group, role, self.dark.get())
    }

    fn shown(&self, all: &Colors, group: usize, role: Slot, dark: bool) -> Color {
        let disabled = group == DISABLED;
        let themed = || {
            self.theme
                .get()
                .filter(|_| !dark)
                .and_then(|theme| theme(GROUP.props[role - group::ALTERNATE_BASE].name, disabled))
        };
        all.get(group, role).or_else(themed).unwrap_or_else(|| color(role, disabled, dark))
    }

    fn edit(&self, f: impl FnOnce(&mut Colors)) {
        f(Rc::make_mut(&mut self.own.borrow_mut()));
    }
}

fn state(p: &Obj) -> &Palette {
    p.state().expect("only palettes are asked for their colors")
}

/// The palette a group belongs to, and which of its groups it is.
fn home(g: &Obj) -> Option<(Obj, usize)> {
    let p = g.parent().filter(|p| p.is_class(&PALETTE))?;
    let at = GROUPS.iter().position(|&s| p.has_group(s) && p.obj(s).as_ref() == Some(g))?;
    Some((p, at))
}

/// Where the palette of an item or a window is.
fn slot_of(owner: &Obj) -> Option<Slot> {
    match () {
        () if item::is_item(owner) => Some(i::PALETTE),
        () if owner.is_class(&WINDOW) => Some(w::PALETTE),
        () => None,
    }
}

fn owner(p: &Obj) -> Option<(Obj, Slot)> {
    let o = p.parent()?;
    let slot = slot_of(&o)?;
    (o.has_group(slot) && o.obj(slot).as_ref() == Some(p)).then_some((o, slot))
}

fn palette_of(o: &Obj) -> Option<Obj> {
    let slot = slot_of(o)?;
    if o.has_group(slot) { o.obj(slot) } else { None }
}

fn inherited(o: &Obj) -> Option<Rc<Colors>> {
    let above = std::iter::successors(item::parent_item(o), item::parent_item).find_map(|p| palette_of(&p));
    let p = above.or_else(|| palette_of(&scene::of(o)?.owner()?))?;
    Some(state(&p).all.borrow().clone())
}

fn group_of(o: &Obj) -> usize {
    if !item::is_item(o) {
        return ACTIVE;
    }
    if !o.flag(i::ENABLED) {
        return DISABLED;
    }
    if scene::of(o).is_none_or(|s| s.is_active()) { ACTIVE } else { INACTIVE }
}

/// Takes over what its surroundings have now, and tells of the difference. False when there is none.
fn refresh(p: &Obj) -> bool {
    change(p, resolved(p), state(p).group.get())
}

fn resolved(p: &Obj) -> Rc<Colors> {
    let own = state(p).own.borrow().clone();
    match owner(p).filter(|(o, _)| item::is_item(o)).and_then(|(o, _)| inherited(&o)) {
        Some(below) if *own == Colors::default() => below,
        Some(below) => Rc::new(own.over(&below)),
        None => own,
    }
}

fn change(p: &Obj, all: Rc<Colors>, group: usize) -> bool {
    change_scheme(p, all, group, state(p).dark.get())
}
fn change_scheme(p: &Obj, all: Rc<Colors>, group: usize, dark: bool) -> bool {
    let s = state(p);
    let previous = s.dark.replace(dark);
    let (was, was_in) = (s.all.replace(all.clone()), s.group.replace(group));
    if was == all && was_in == group && dark == previous {
        return false;
    }
    let differs = |a: usize, b: usize| {
        let mut roles = ROLES.collect::<Vec<_>>();
        roles.retain(|r| s.shown(&was, a, *r, previous) != s.shown(&all, b, *r, dark));
        roles
    };
    let now = differs(was_in, group);
    let groups = [ACTIVE, INACTIVE, DISABLED].map(|g| differs(g, g));
    if now.is_empty() && groups.iter().all(Vec::is_empty) && was_in == group {
        return true;
    }
    now.into_iter().for_each(|role| p.announce(role));
    for (slot, roles) in GROUPS.into_iter().zip(groups) {
        if roles.is_empty() || !p.has_group(slot) {
            continue;
        }
        if let Some(g) = p.obj(slot) {
            roles.into_iter().for_each(|role| g.announce(role));
            g.emit(group::CHANGED, &[]);
        }
    }
    p.emit(group::CHANGED, &[]);
    if let Some((o, slot)) = owner(p) {
        o.announce(slot);
    }
    true
}

/// The palettes in the tree from `o` on, as far as it changes them.
pub(crate) fn surroundings_changed(o: &Obj) {
    if !item::inherits(o, item::PALETTE_USED) {
        return;
    }
    if palette_of(o).is_some_and(|p| !refresh(&p)) {
        return;
    }
    item::present_children(o).iter().for_each(surroundings_changed);
}

/// An item was enabled or disabled.
pub(crate) fn enabled_changed(o: &Obj) {
    if let Some(p) = palette_of(o) {
        let all = state(&p).all.borrow().clone();
        change(&p, all, group_of(o));
    }
}

/// The window of all in the tree became active, or it isn't any more.
pub(crate) fn active_changed(o: &Obj) {
    enabled_changed(o);
    item::children(o).iter().for_each(active_changed);
}

fn apply(p: &Obj) {
    if !refresh(p) {
        return;
    }
    match owner(p) {
        Some((o, i::PALETTE)) if item::is_item(&o) => item::children(&o).iter().for_each(surroundings_changed),
        Some((o, _)) => o.obj(w::CONTENT_ITEM).iter().for_each(surroundings_changed),
        None => {}
    }
}

/// Gives an item or a window the colors of a palette, or none of its own.
pub(crate) fn assign(o: &Obj, slot: Slot, v: &Value) {
    if matches!(v, Value::Null) {
        o.engine().warn(&Error::new("Palette cannot be null."));
        return;
    }
    let Some(p) = o.group(slot) else { return };
    let from = v.as_object().and_then(|from| from.state::<Palette>().map(|s| s.all.borrow().clone()));
    *state(&p).own.borrow_mut() = from.unwrap_or_default();
    apply(&p);
}

impl Native for Palette {
    fn begin(&self, p: &Obj) {
        self.scheme.get_or_init(|| {
            observe_scheme(p, |p, dark| {
                let s = state(p);
                if !p.is_complete() {
                    s.dark.set(dark);
                    return;
                }
                let all = s.all.borrow().clone();
                change_scheme(p, all, s.group.get(), dark);
            })
        });
    }

    fn adopted(&self, p: &Obj, parent: &Obj) {
        if item::is_item(parent) {
            item::mark_path(Some(parent.clone()), item::PALETTE_USED);
        }
        *self.all.borrow_mut() = resolved(p);
        let owner = owner(p).map(|(o, _)| o);
        self.group.set(owner.as_ref().map_or(ACTIVE, group_of));
        self.theme.set(owner.and_then(|o| (p.engine().provided::<Themes>()?.0)(&o)));
    }

    fn filter(&self, p: &Obj, slot: Slot, v: Value) -> Option<Value> {
        let Some(at) = GROUPS.iter().position(|s| *s == slot) else { return Some(v) };
        let Some(g) = v.as_object() else {
            self.edit(|own| own.0[at].clear());
            apply(p);
            return None;
        };
        let colors = match home(&g) {
            Some((from, _)) => state(&from).all.borrow().0[at].clone(),
            None if g.parent().as_ref() == Some(p) => {
                g.state::<Group>().map(|g| g.0.borrow().clone()).unwrap_or_default()
            }
            None => {
                p.engine().warn(&Error::new("Color group should be a part of QQuickPalette."));
                return None;
            }
        };
        self.edit(|own| own.0[at] = colors);
        apply(p);
        None
    }

    fn reset(&self, p: &Obj, slot: Slot) -> bool {
        GROUPS.contains(&slot) && self.filter(p, slot, Value::Undefined).is_none()
    }
}

/// The colors of a group on its own.
#[derive(Default)]
struct Group(RefCell<Vec<(Slot, Color)>>);

impl Group {
    fn write(&self, o: &Obj, role: Slot, c: Option<Color>) {
        if o.is_class(&PALETTE) {
            state(o).edit(|own| (0..GROUPS.len()).for_each(|g| own.set(g, role, c)));
            return apply(o);
        }
        if let Some((p, at)) = home(o) {
            state(&p).edit(|own| own.set(at, role, c));
            return apply(&p);
        }
        let old = self.read(o, role);
        self.0.borrow_mut().retain(|(r, _)| *r != role);
        self.0.borrow_mut().extend(c.map(|c| (role, c)));
        if !old.same(&self.read(o, role)) {
            o.announce(role);
            o.emit(group::CHANGED, &[]);
        }
    }
}

impl Native for Group {
    fn read(&self, o: &Obj, role: Slot) -> Value {
        if !ROLES.contains(&role) {
            return Value::Undefined;
        }
        if let Some(p) = o.state::<Palette>() {
            return Value::Color(p.color(p.group.get(), role));
        }
        if let Some((p, at)) = home(o) {
            return Value::Color(state(&p).color(at, role));
        }
        let own = self.0.borrow().iter().find(|(r, _)| *r == role).map(|(_, c)| *c);
        Value::Color(own.unwrap_or_else(|| {
            color(role, false, qt_api::style_hints(o.engine()).num(qt_api::hints::COLOR_SCHEME) == 2.)
        }))
    }

    fn filter(&self, o: &Obj, role: Slot, v: Value) -> Option<Value> {
        if !ROLES.contains(&role) {
            return Some(v);
        }
        self.write(o, role, v.as_color());
        None
    }

    fn reset(&self, o: &Obj, role: Slot) -> bool {
        if ROLES.contains(&role) {
            self.write(o, role, None);
        }
        ROLES.contains(&role)
    }
}

pub fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Palette", &PALETTE), ("SystemPalette", &SYSTEM), ("ColorGroup", &GROUP)])
}
