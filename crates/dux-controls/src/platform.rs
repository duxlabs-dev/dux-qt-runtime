// Ported from dux-qt-runtime (LGPL-3.0-only).
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::{Engine, Error, Native, Obj, Slot, Value, class};
use dux_engine::{SigId, qt_api};
use dux_quick::{
    host::{Host, platform_id},
    image::{self, image_base},
    key_sequence::Sequence,
    settling,
};
use dux_scene::{AppEvent, MenuItem, MenuPlace, Pixels, TrayEvent, TrayIcon};

mod dialogs;

/// Who shows trays, menus and dialogs. Offscreen nobody does, as in Qt.
fn platform(e: &Engine) -> Option<Rc<dyn dux_scene::Platform>> {
    dux_quick::host::platform(e).filter(|p| p.plugin_name() != "offscreen")
}

pub fn register(e: &Engine) {
    dialogs::register(e);
    e.register(
        "Qt.labs.platform",
        &[],
        &[
            ("SystemTrayIcon", &TRAY),
            ("Menu", &MENU),
            ("MenuItem", &ITEM),
            ("MenuSeparator", &SEPARATOR),
            ("MenuBar", &BAR),
            ("MenuItemGroup", &GROUP),
        ],
    );
}

class! {
    ICON "PlatformIcon", mod icon {
        state: |_| Rc::new(Icon);
        props {
            SOURCE "source": Ty::Url, flag::FINAL;
            NAME "name": Ty::String, flag::FINAL;
            MASK "mask": Ty::Bool, flag::FINAL;
        }
    }
}
class! {
    TRAY "QPlatformSystemTrayIcon", mod tray {
        state: |_| Rc::new(Tray(RefCell::default(), platform_id()));
        props {
            AVAILABLE "available": Ty::Bool, flag::READONLY | flag::FINAL;
            MESSAGES "supportsMessages": Ty::Bool, flag::READONLY | flag::FINAL;
            VISIBLE "visible": Ty::Bool, flag::FINAL;
            ICON "icon": Ty::Group(&ICON), flag::FINAL;
            TOOLTIP "tooltip": Ty::String, flag::FINAL;
            MENU "menu": Ty::Object("QPlatformMenu"), flag::FINAL;
            GEOMETRY "geometry": Ty::Rect, flag::READONLY | flag::FINAL;
        }
        signals {
            ACTIVATED "activated"("reason");
            CLICK "messageClicked";
        }
        methods {
            "show" => |o, _| visible(o, true);
            "hide" => |o, _| visible(o, false);
            "showMessage" => |o, _| { o.warn("tray messages unavailable"); Ok(Value::Undefined) };
        }
        enums {
            "ActivationReason" { Unknown = 0, Context = 1, DoubleClick = 2, Trigger = 3, MiddleClick = 4 }
            "MessageIcon" { NoIcon = 0, Information = 1, Warning = 2, Critical = 3 }
        }
    }
}
class! {
    MENU "QPlatformMenu", mod menu {
        state: |_| Rc::new(Menu::new());
        default: "data";
        props {
            BAR "menuBar": Ty::Object("QQuickLabsPlatformMenuBar"), flag::READONLY | flag::FINAL;
            PARENT "parentMenu": Ty::Object("QPlatformMenu"), flag::READONLY | flag::FINAL;
            TRAY "systemTrayIcon": Ty::Object("QPlatformSystemTrayIcon"), flag::READONLY | flag::FINAL;
            ITEM "menuItem": Ty::Object("QPlatformMenuItem"), flag::READONLY | flag::COMPUTED | flag::FINAL;
            DATA "data": Ty::List(""), flag::FINAL;
            ITEMS "items": Ty::List("QPlatformMenuItem"), flag::FINAL;
            ENABLED "enabled": Ty::Bool, flag::FINAL => Def::Bool(true);
            VISIBLE "visible": Ty::Bool, flag::FINAL => Def::Bool(true);
            MIN "minimumWidth": Ty::Int, flag::FINAL => Def::Num(-1.);
            TYPE "type": Ty::Int, flag::FINAL;
            TITLE "title": Ty::String, flag::FINAL;
            FONT "font": Ty::Font, flag::FINAL;
            ICON "icon": Ty::Group(&ICON), flag::FINAL;
        }
        signals {
            SHOW "aboutToShow";
            HIDE "aboutToHide";
        }
        methods {
            "open" => open;
            "close" => |o, _| { hidden(o); Ok(Value::Undefined) };
            "addItem" => |o, a| insert_item(o, None, given(a, 0, &ITEM)?);
            "addMenu" => |o, a| insert_menu(o, None, given(a, 0, &MENU)?);
            "insertItem" => |o, a| insert_item(o, index(a)?, given(a, 1, &ITEM)?);
            "insertMenu" => |o, a| insert_menu(o, index(a)?, given(a, 1, &MENU)?);
            "removeItem" => |o, a| remove_item(o, given(a, 0, &ITEM)?);
            "removeMenu" => |o, a| remove_menu(o, given(a, 0, &MENU)?);
            "clear" => |o, _| clear_menu(o);
        }
        enums {
            "MenuType" { DefaultMenu = 0, EditMenu = 1 }
        }
    }
}
class! {
    ITEM "QPlatformMenuItem", mod action {
        state: |_| Rc::new(Action { enabled: Cell::new(true), visible: Cell::new(true) });
        tells: true;
        props {
            MENU "menu": Ty::Object("QPlatformMenu"), flag::READONLY | flag::FINAL;
            SUB "subMenu": Ty::Object("QPlatformMenu"), flag::READONLY | flag::FINAL;
            GROUP "group": Ty::Object("QQuickLabsPlatformMenuItemGroup"), flag::FINAL;
            ENABLED "enabled": Ty::Bool, flag::FINAL => Def::Bool(true);
            VISIBLE "visible": Ty::Bool, flag::FINAL => Def::Bool(true);
            SEPARATOR "separator": Ty::Bool, flag::FINAL;
            CHECKABLE "checkable": Ty::Bool, flag::FINAL;
            CHECKED "checked": Ty::Bool, flag::FINAL;
            ROLE "role": Ty::Int, flag::FINAL => Def::Num(1.);
            TEXT "text": Ty::String, flag::FINAL;
            FONT "font": Ty::Font, flag::FINAL;
            SHORTCUT "shortcut": Ty::Var, flag::FINAL;
            ICON "icon": Ty::Group(&ICON), flag::FINAL;
        }
        signals {
            TRIGGERED "triggered";
            HOVERED "hovered";
        }
        methods {
            "toggle" => |o, _| {
                if o.flag(action::CHECKABLE) {
                    o.set(action::CHECKED, !o.flag(action::CHECKED))
                }
                Ok(Value::Undefined)
            };
        }
        enums {
            "MenuRole" {
                NoRole = 0, TextHeuristicRole = 1, ApplicationSpecificRole = 2, AboutQtRole = 3,
                AboutRole = 4, PreferencesRole = 5, QuitRole = 6, CutRole = 7, CopyRole = 8,
                PasteRole = 9, SelectAllRole = 10, RoleCount = 11
            }
        }
    }
}
class! {
    SEPARATOR "QPlatformMenuItem": ITEM, mod separator {
        state: |_| Rc::new(Separator);
    }
}
class! {
    BAR "QQuickLabsPlatformMenuBar", mod bar {
        state: |_| Rc::new(Bar);
        default: "data";
        props {
            MENUS "menus": Ty::List("QPlatformMenu"), flag::FINAL;
            DATA "data": Ty::List(""), flag::FINAL;
            WINDOW "window": Ty::Object(""), flag::FINAL;
        }
        methods {
            "addMenu" => |o, a| insert_into_bar(o, None, given(a, 0, &MENU)?);
            "insertMenu" => |o, a| insert_into_bar(o, index(a)?, given(a, 1, &MENU)?);
            "removeMenu" => |o, a| remove_from_bar(o, given(a, 0, &MENU)?);
            "clear()" => |o, _| clear_bar(o);
        }
    }
}
class! {
    GROUP "QQuickLabsPlatformMenuItemGroup", mod group {
        state: |_| Rc::new(Group);
        tells: true;
        props {
            ITEMS "items": Ty::List("QPlatformMenuItem"), flag::FINAL;
            ENABLED "enabled": Ty::Bool, flag::FINAL => Def::Bool(true);
            VISIBLE "visible": Ty::Bool, flag::FINAL => Def::Bool(true);
            EXCLUSIVE "exclusive": Ty::Bool, flag::FINAL => Def::Bool(true);
            CHECKED "checkedItem": Ty::Object("QPlatformMenuItem"), flag::FINAL;
        }
        signals {
            TRIGGERED "triggered"("item");
            HOVERED "hovered"("item");
        }
        methods {
            "addItem" => |o, a| { join(o, given(a, 0, &ITEM)?); Ok(Value::Undefined) };
            "removeItem" => |o, a| { part(o, given(a, 0, &ITEM)?); Ok(Value::Undefined) };
            "clear()" => |o, _| {
                for i in o.objects(group::ITEMS) {
                    let_go(o, &i)
                }
                o.announce(group::ITEMS);
                Ok(Value::Undefined)
            };
        }
    }
}
struct Separator;
impl Native for Separator {
    fn begin(&self, o: &Obj) {
        o.set_quiet(action::SEPARATOR, true)
    }
}
fn visible(o: &Obj, on: bool) -> Result<Value, Error> {
    o.set(tray::VISIBLE, on);
    Ok(Value::Undefined)
}
struct Icon;
impl Native for Icon {
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        let Some(p) = o.parent() else { return };
        if p.is_class(&TRAY) {
            show_icon(&p, o);
            p.announce(tray::ICON);
            publish(&p)
        } else if p.is_class(&ITEM) {
            p.announce(action::ICON)
        } else if p.is_class(&MENU) {
            if let Some(i) = known_item(&p).and_then(|i| i.group(action::ICON)) {
                i.set(s, o.get(s))
            }
            p.announce(menu::ICON)
        }
    }
}
fn show_icon(o: &Obj, icon: &Obj) {
    if platform(o.engine()).is_none() {
        return;
    }
    let mut url = icon.get(icon::SOURCE).text().to_string();
    if url.is_empty() && !icon.string(icon::NAME).is_empty() {
        url = format!("image://icon/{}", icon.string(icon::NAME))
    }
    let image = o.state::<Tray>().unwrap().0.borrow().clone();
    if let Some(image) = image {
        image.set(image_base::SOURCE, Value::Url(url.into()))
    }
}
struct Tray(RefCell<Option<Obj>>, u64);
fn tray_id(o: &Obj) -> u64 {
    o.state::<Tray>().unwrap().1
}
impl Native for Tray {
    fn begin(&self, o: &Obj) {
        o.set_quiet(tray::AVAILABLE, platform(o.engine()).is_some());
        let image = Obj::of(o.engine(), &image::IMAGE);
        image.set_parent(Some(o));
        image.set(image_base::ASYNC, true);
        let weak = o.downgrade();
        image.on(SigId::changed(image_base::STATUS), move |_, _| {
            if let Some(o) = weak.upgrade() {
                publish(&o)
            }
        });
        self.0.replace(Some(image));
        if let Some(host) = o.engine().provided::<Host>() {
            host.on_event_of(o, tray_event);
        }
    }
    fn complete(&self, o: &Obj) {
        settling::after(o, publish)
    }
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        if s == tray::MENU {
            if let Some(m) = old.as_object()
                && m.obj(menu::TRAY).as_ref() == Some(o)
            {
                m.set(menu::TRAY, Value::Null)
            }
            if let Some(m) = o.obj(s) {
                m.set(menu::TRAY, o.clone())
            }
        }
        publish(o)
    }
    fn leaving(&self, o: &Obj) {
        if let Some(p) = platform(o.engine()) {
            p.tray(tray_id(o), None)
        }
    }
}
fn tray_event(o: &Obj, event: &AppEvent) {
    match event {
        AppEvent::Tray { id, event } if *id == tray_id(o) => {
            let menu = || o.obj(tray::MENU);
            let reason = match event {
                TrayEvent::MenuShown | TrayEvent::MenuHidden => {
                    if let Some(m) = menu() {
                        m.emit(if *event == TrayEvent::MenuShown { menu::SHOW } else { menu::HIDE }, &[])
                    }
                    return;
                }
                TrayEvent::Opened => 0,
                TrayEvent::Activated => 3,
                TrayEvent::DoubleClicked => 2,
                TrayEvent::MiddleClicked => 4,
                TrayEvent::MenuRequested => 1,
            };
            o.emit(tray::ACTIVATED, &[reason.into()])
        }
        AppEvent::Menu { id, item: Some(id_item) } if *id == tray_id(o) => {
            if let Some(m) = o.obj(tray::MENU) {
                dispatch(&m, *id_item)
            }
        }
        _ => {}
    }
}
fn publish(o: &Obj) {
    if !o.is_complete() || o.is_ending() || !settling::ready(o) {
        return;
    }
    let Some(p) = platform(o.engine()) else { return };
    let spec = o.flag(tray::VISIBLE).then(|| {
        let icon = o.state::<Tray>().unwrap().0.borrow().as_ref().and_then(image::pixels);
        // The platform keeps it for as long as it shows it.
        let icon = icon.map(|p| Rc::new(Pixels { width: p.width, height: p.height, rgba: p.rgba.clone() }));
        TrayIcon {
            name: qt_api::application(o.engine()).string(qt_api::application::NAME).to_string(),
            icon,
            template: o.group(tray::ICON).unwrap().flag(icon::MASK),
            tooltip: o.string(tray::TOOLTIP).to_string(),
            menu: o.obj(tray::MENU).map_or_else(Vec::new, |m| build(&m)),
        }
    });
    p.tray(tray_id(o), spec)
}
struct Menu {
    id: u64,
    /// What stands for it in the menu around it. Made when first asked for.
    item: RefCell<Option<Obj>>,
    open: Cell<bool>,
}
impl Menu {
    fn new() -> Self {
        Self { id: platform_id(), item: RefCell::default(), open: Cell::default() }
    }
}
impl Native for Menu {
    fn begin(&self, o: &Obj) {
        if let Some(host) = o.engine().provided::<Host>() {
            host.on_event_of(o, |m, event| {
                if let AppEvent::Menu { id, item } = event
                    && *id == m.state::<Menu>().unwrap().id
                {
                    closed(m, *item)
                }
            });
        }
    }
    fn read(&self, o: &Obj, _: Slot) -> Value {
        item_of(o).into()
    }
    fn append(&self, o: &Obj, s: Slot, i: &Obj) -> bool {
        match s {
            menu::DATA if i.is_class(&MENU) => drop(insert_menu(o, None, Some(i.clone()))),
            menu::DATA if i.is_class(&ITEM) => drop(insert_item(o, None, Some(i.clone()))),
            menu::ITEMS => drop(insert_item(o, None, Some(i.clone()))),
            _ => {}
        }
        s == menu::ITEMS
    }
    fn list_cleared(&self, o: &Obj, s: Slot, before: &[Obj]) {
        if s == menu::ITEMS {
            for i in before {
                leave_menu(o, i)
            }
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        let same = match s {
            menu::TITLE => action::TEXT,
            menu::ENABLED => action::ENABLED,
            menu::VISIBLE => action::VISIBLE,
            _ => return refresh(o),
        };
        if let Some(i) = known_item(o) {
            i.set(same, o.get(s))
        }
        refresh(o)
    }
    fn leaving(&self, o: &Obj) {
        if let Some(i) = known_item(o) {
            forget_item(&i)
        }
        if let Some(b) = o.obj(menu::BAR).filter(|b| !b.is_ending()) {
            let _ = remove_from_bar(&b, Some(o.clone()));
        }
    }
}
fn known_item(m: &Obj) -> Option<Obj> {
    m.state::<Menu>()?.item.borrow().clone()
}
fn item_of(m: &Obj) -> Obj {
    if let Some(i) = known_item(m) {
        return i;
    }
    let i = Obj::of(m.engine(), &ITEM);
    i.set_parent(Some(m));
    i.set_quiet(action::SUB, m.clone());
    i.set(action::TEXT, m.get(menu::TITLE));
    i.set(action::ENABLED, m.get(menu::ENABLED));
    i.set(action::VISIBLE, m.get(menu::VISIBLE));
    if let (Some(from), Some(to)) = (m.group(menu::ICON), i.group(action::ICON)) {
        for s in [icon::SOURCE, icon::NAME, icon::MASK] {
            to.set(s, from.get(s))
        }
    }
    m.state::<Menu>().unwrap().item.replace(Some(i.clone()));
    i
}
/// The native menu is gone, with an item chosen or none.
fn closed(m: &Obj, item: Option<u64>) {
    // As AppKit tells Qt: an item of the menu itself comes after the end, one of a submenu before it.
    if item.is_some_and(|id| m.objects(menu::ITEMS).iter().any(|i| i.id() == id)) {
        hidden(m)
    }
    if let Some(id) = item {
        dispatch(m, id)
    }
    hidden(m)
}
fn hidden(m: &Obj) {
    if m.state::<Menu>().unwrap().open.replace(false) {
        m.emit(menu::HIDE, &[])
    }
}

/// A method's argument that is an object of the class, or null.
fn given(a: &[Value], n: usize, class: &'static dux_engine::Class) -> Result<Option<Obj>, Error> {
    match a.get(n) {
        None => Err(Error::new("Insufficient arguments")),
        Some(v) if v.is_nullish() => Ok(None),
        Some(v) => v.as_object().filter(|o| o.is_class(class)).map(Some).ok_or_else(|| {
            Error::new("TypeError: Passing incompatible arguments to C++ functions from JavaScript is not allowed.")
        }),
    }
}
fn index(a: &[Value]) -> Result<Option<usize>, Error> {
    match a {
        [n, _, ..] => Ok(Some(n.number().max(0.) as usize)),
        _ => Err(Error::new("Insufficient arguments")),
    }
}
/// Changes a list without telling. `false` when it stays as it is.
fn edit(o: &Obj, s: Slot, f: impl FnOnce(&mut dux_engine::Items)) -> bool {
    let Value::List(l) = o.get(s) else { return false };
    l.edit(|v| {
        let before = v.len();
        f(v);
        v.len() != before
    })
}
fn put(o: &Obj, s: Slot, at: Option<usize>, i: &Obj) -> bool {
    edit(o, s, |v| {
        if !v.contains(i) {
            v.insert(at.unwrap_or(v.len()).min(v.len()), i.clone())
        }
    })
}
fn take(o: &Obj, s: Slot, i: &Obj) -> bool {
    edit(o, s, |v| v.retain(|o| o != i))
}

/// Whether `inner` is the menu or in one of its submenus.
fn holds(menu: &Obj, inner: &Obj) -> bool {
    menu == inner || menu.objects(menu::ITEMS).iter().filter_map(|i| i.obj(action::SUB)).any(|m| holds(&m, inner))
}
fn fits(o: &Obj, m: &Obj) -> bool {
    let free = !holds(m, o);
    if !free {
        o.warn("a menu can't be in itself")
    }
    free
}
fn insert_item(o: &Obj, at: Option<usize>, i: Option<Obj>) -> Result<Value, Error> {
    if let Some(i) = i
        && i.obj(action::SUB).is_none_or(|m| fits(o, &m))
        && put(o, menu::ITEMS, at, &i)
    {
        i.set(action::MENU, o.clone());
        refresh(o);
        o.announce(menu::ITEMS)
    }
    Ok(Value::Undefined)
}
fn insert_menu(o: &Obj, at: Option<usize>, m: Option<Obj>) -> Result<Value, Error> {
    let Some(m) = m.filter(|m| fits(o, m)) else { return Ok(Value::Undefined) };
    m.set(menu::PARENT, o.clone());
    insert_item(o, at, Some(item_of(&m)))
}
fn leave_menu(o: &Obj, i: &Obj) {
    if i.obj(action::MENU).as_ref() == Some(o) {
        i.set(action::MENU, Value::Null)
    }
}
fn remove_item(o: &Obj, i: Option<Obj>) -> Result<Value, Error> {
    if let Some(i) = i
        && take(o, menu::ITEMS, &i)
    {
        take(o, menu::DATA, &i);
        leave_menu(o, &i);
        refresh(o);
        o.announce(menu::ITEMS)
    }
    Ok(Value::Undefined)
}
fn remove_menu(o: &Obj, m: Option<Obj>) -> Result<Value, Error> {
    let Some(m) = m.filter(|m| m.obj(menu::PARENT).as_ref() == Some(o)) else { return Ok(Value::Undefined) };
    take(o, menu::DATA, &m);
    m.set(menu::PARENT, Value::Null);
    remove_item(o, known_item(&m))
}
fn clear_menu(o: &Obj) -> Result<Value, Error> {
    let before = o.objects(menu::ITEMS);
    if edit(o, menu::ITEMS, |v| v.clear()) {
        for i in &before {
            take(o, menu::DATA, i);
            if let Some(m) = i.obj(action::SUB) {
                take(o, menu::DATA, &m);
                if m.obj(menu::PARENT).as_ref() == Some(o) {
                    m.set(menu::PARENT, Value::Null)
                }
            }
            leave_menu(o, i)
        }
        refresh(o);
        o.announce(menu::ITEMS);
        // The items end with it, as in Qt. Its menus stay.
        for i in before.iter().filter(|i| i.obj(action::SUB).is_none()) {
            i.destroy()
        }
    }
    Ok(Value::Undefined)
}

struct Bar;
impl Native for Bar {
    fn append(&self, o: &Obj, s: Slot, m: &Obj) -> bool {
        if s == bar::DATA && m.is_class(&MENU) && put(o, bar::MENUS, None, m) {
            m.set(menu::BAR, o.clone())
        }
        if s == bar::MENUS {
            let _ = insert_into_bar(o, None, Some(m.clone()));
        }
        s == bar::MENUS
    }
    fn list_cleared(&self, o: &Obj, s: Slot, before: &[Obj]) {
        if s == bar::MENUS {
            for m in before {
                leave_bar(o, m)
            }
        }
    }
    fn complete(&self, o: &Obj) {
        if platform(o.engine()).is_some() {
            o.warn("no native backend for menu bars")
        }
    }
}
fn leave_bar(o: &Obj, m: &Obj) {
    if m.obj(menu::BAR).as_ref() == Some(o) {
        m.set(menu::BAR, Value::Null)
    }
}
fn insert_into_bar(o: &Obj, at: Option<usize>, m: Option<Obj>) -> Result<Value, Error> {
    if let Some(m) = m
        && put(o, bar::MENUS, at, &m)
    {
        put(o, bar::DATA, None, &m);
        m.set(menu::BAR, o.clone());
        o.announce(bar::MENUS)
    }
    Ok(Value::Undefined)
}
fn remove_from_bar(o: &Obj, m: Option<Obj>) -> Result<Value, Error> {
    if let Some(m) = m
        && take(o, bar::MENUS, &m)
    {
        take(o, bar::DATA, &m);
        leave_bar(o, &m);
        o.announce(bar::MENUS)
    }
    Ok(Value::Undefined)
}
fn clear_bar(o: &Obj) -> Result<Value, Error> {
    let before = o.objects(bar::MENUS);
    if edit(o, bar::MENUS, |v| v.clear()) {
        for m in &before {
            take(o, bar::DATA, m);
            leave_bar(o, m)
        }
        o.announce(bar::MENUS);
        before.iter().for_each(Obj::destroy)
    }
    Ok(Value::Undefined)
}

struct Group;
impl Native for Group {
    fn append(&self, o: &Obj, s: Slot, i: &Obj) -> bool {
        if s == group::ITEMS {
            join(o, Some(i.clone()))
        }
        s == group::ITEMS
    }
    fn list_cleared(&self, o: &Obj, s: Slot, before: &[Obj]) {
        if s == group::ITEMS {
            for i in before {
                let_go(o, i)
            }
        }
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        // The one before is unchecked before the group tells of the next.
        if s == group::CHECKED
            && let Some(before) = o.obj(s)
            && v.as_object().as_ref() != Some(&before)
        {
            before.set(action::CHECKED, false)
        }
        Some(v)
    }
    fn announced(&self, o: &Obj, s: Slot) {
        if s == group::CHECKED
            && let Some(i) = o.obj(s)
        {
            i.set(action::CHECKED, true)
        }
        if s == group::ENABLED || s == group::VISIBLE {
            for i in o.objects(group::ITEMS) {
                follow(&i, if s == group::ENABLED { action::ENABLED } else { action::VISIBLE })
            }
        }
    }
}
fn join(g: &Obj, i: Option<Obj>) {
    let Some(i) = i.filter(|i| put(g, group::ITEMS, None, i)) else { return };
    if let Some(before) = i.obj(action::GROUP) {
        i.set_quiet(action::GROUP, Value::Null);
        part(&before, Some(i.clone()))
    }
    i.set_quiet(action::GROUP, g.clone());
    i.announce(action::GROUP);
    follow(&i, action::ENABLED);
    follow(&i, action::VISIBLE);
    if i.flag(action::CHECKED) {
        g.set(group::CHECKED, i)
    }
    g.announce(group::ITEMS)
}
fn part(g: &Obj, i: Option<Obj>) {
    if let Some(i) = i
        && take(g, group::ITEMS, &i)
    {
        let_go(g, &i);
        g.announce(group::ITEMS)
    }
}
/// Takes an item out of a group. Announcing the group's items is left to the caller.
fn let_go(g: &Obj, i: &Obj) {
    take(g, group::ITEMS, i);
    if i.obj(action::GROUP).as_ref() == Some(g) {
        i.set_quiet(action::GROUP, Value::Null);
        i.announce(action::GROUP);
        follow(i, action::ENABLED);
        follow(i, action::VISIBLE)
    }
    if g.obj(group::CHECKED).as_ref() == Some(i) {
        g.set(group::CHECKED, Value::Null)
    }
}

/// What was set of its own: `enabled` and `visible` read false when the group's are.
struct Action {
    enabled: Cell<bool>,
    visible: Cell<bool>,
}
fn shared(o: &Obj, s: Slot) -> bool {
    let of = if s == action::ENABLED { group::ENABLED } else { group::VISIBLE };
    o.obj(action::GROUP).is_none_or(|g| g.flag(of))
}
/// Has an item's `enabled` or `visible` read what it is with its group.
fn follow(i: &Obj, s: Slot) {
    let own = i.state::<Action>().unwrap();
    let on = if s == action::ENABLED { own.enabled.get() } else { own.visible.get() } && shared(i, s);
    if i.flag(s) != on {
        i.set_quiet(s, on);
        i.announce(s);
        touch(i)
    }
}
fn touch(i: &Obj) {
    if let Some(m) = i.obj(action::MENU) {
        refresh(&m)
    }
}
impl Native for Action {
    fn begin(&self, o: &Obj) {
        for (signal, told) in [(action::TRIGGERED, group::TRIGGERED), (action::HOVERED, group::HOVERED)] {
            o.on(signal, move |o, _| {
                if let Some(g) = o.obj(action::GROUP) {
                    g.emit(told, &[o.clone().into()])
                }
            });
        }
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        match s {
            action::ENABLED | action::VISIBLE => {
                if s == action::ENABLED { &self.enabled } else { &self.visible }.set(v.truthy());
                Some(Value::Bool(v.truthy() && shared(o, s)))
            }
            action::CHECKED => {
                if v.truthy() && !o.flag(action::CHECKED) {
                    o.set(action::CHECKABLE, true)
                }
                Some(v)
            }
            action::GROUP => {
                let (old, new) = (o.obj(s), v.as_object());
                if old == new {
                    return None;
                }
                if let Some(g) = new {
                    join(&g, Some(o.clone()));
                    // Qt tells of it again after the group did.
                    o.announce(s)
                } else if let Some(g) = old {
                    part(&g, Some(o.clone()))
                }
                None
            }
            _ => Some(v),
        }
    }
    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        touch(o)
    }
    fn announced(&self, o: &Obj, s: Slot) {
        if s == action::CHECKED
            && o.flag(s)
            && let Some(g) = o.obj(action::GROUP)
            && g.flag(group::EXCLUSIVE)
        {
            g.set(group::CHECKED, o.clone())
        }
    }
    fn leaving(&self, o: &Obj) {
        forget_item(o)
    }
}
/// Has the menu and the group of an item that goes do without it.
fn forget_item(i: &Obj) {
    if let Some(m) = i.obj(action::MENU).filter(|m| !m.is_ending()) {
        let _ = remove_item(&m, Some(i.clone()));
    }
    if let Some(g) = i.obj(action::GROUP).filter(|g| !g.is_ending()) {
        part(&g, Some(i.clone()))
    }
}
fn refresh(m: &Obj) {
    if let Some(t) = m.obj(menu::TRAY) {
        publish(&t)
    } else if let Some(i) = known_item(m) {
        touch(&i)
    }
}
fn build(m: &Obj) -> Vec<MenuItem> {
    m.objects(menu::ITEMS)
        .into_iter()
        .filter(|i| i.flag(action::VISIBLE))
        .map(|i| {
            if i.flag(action::SEPARATOR) {
                return MenuItem::Separator;
            }
            let keys = Sequence::of(&i.get(action::SHORTCUT), i.engine());
            MenuItem::Action {
                id: i.id(),
                text: i.string(action::TEXT).to_string(),
                enabled: i.flag(action::ENABLED),
                checked: i.flag(action::CHECKABLE).then(|| i.flag(action::CHECKED)),
                shortcut: keys.first().map(Sequence::portable).unwrap_or_default(),
                children: i.obj(action::SUB).map_or_else(Vec::new, |m| build(&m)),
            }
        })
        .collect()
}
fn dispatch(m: &Obj, id: u64) {
    for i in m.objects(menu::ITEMS) {
        if i.id() == id {
            return trigger(&i);
        }
        if let Some(m) = i.obj(action::SUB) {
            dispatch(&m, id)
        }
    }
}
/// The item was chosen in the menu.
fn trigger(i: &Obj) {
    if !i.flag(action::ENABLED) || i.flag(action::SEPARATOR) {
        return;
    }
    if i.flag(action::CHECKABLE)
        && !(i.flag(action::CHECKED) && i.obj(action::GROUP).is_some_and(|g| g.flag(group::EXCLUSIVE)))
    {
        i.set(action::CHECKED, !i.flag(action::CHECKED))
    }
    i.emit(action::TRIGGERED, &[]);
}
fn open(o: &Obj, _: &[Value]) -> Result<Value, Error> {
    let state = o.state::<Menu>().unwrap();
    if let Some(p) = platform(o.engine()) {
        if state.open.replace(true) {
            return Ok(Value::Undefined);
        }
        o.emit(menu::SHOW, &[]);
        p.popup_menu(state.id, build(o), MenuPlace::Pointer)
    } else {
        o.warn("menu platform unavailable")
    }
    Ok(Value::Undefined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    pub(super) struct Source(pub String);
    impl dux_engine::Source for Source {
        fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<Error>> {
            dux_qml::compile(url, &self.0).map(Arc::new).map_err(|all| all.into_iter().map(Error::from).collect())
        }
    }
    pub(super) fn qml(text: &str) -> Obj {
        let e = Engine::new(Source(format!("import QtQuick\n{text}")));
        dux_quick::register(&e);
        crate::register(&e);
        e.on_warning(|e| panic!("{e}"));
        e.create("file:///tmp/Test.qml").unwrap_or_else(|all| panic!("{all:?}"))
    }

    #[test]
    fn grouped_actions() {
        let o = qml(r#"import Qt.labs.platform as P
        P.MenuBar {
            id: bar
            P.Menu {
                id: menu
                P.MenuItemGroup { id: choices }
                P.MenuItem { id: a; group: choices; checkable: true; checked: true }
                P.MenuItem { id: b; group: choices; checkable: true }
            }
                        property var second: b
            property bool ok: menu.menuBar === bar && choices.items.length === 2 && choices.checkedItem === b && b.checked && !a.checked
        }"#);
        let b = o.get_named("second").unwrap().as_object().unwrap();
        trigger(&b);
        trigger(&b);
        assert!(o.get_named("ok").unwrap().truthy());
    }
    #[test]
    fn calendar_tray() {
        let o = qml(r#"import Qt.labs.platform as Platform
 Platform.SystemTrayIcon {
 id: tray
 property int reason: -1
 property bool chosen: false
 property string menuSaid
 tooltip: "Calendar"
 visible: true
 icon.mask: true
 onActivated: r => reason = r
 menu: Platform.Menu {
 onAboutToShow: tray.menuSaid += "show,"
 onAboutToHide: tray.menuSaid += "hide,"
 Platform.MenuItem { text: "Open"; onTriggered: tray.chosen = true }
 Platform.MenuItem { separator: true }
 Platform.MenuItem { text: "Quit" }
 }
 }"#);
        let menu = o.obj(tray::MENU).unwrap();
        let actions = build(&menu);
        assert_eq!(actions.len(), 3);
        let MenuItem::Action { id, .. } = actions[0] else { panic!() };
        tray_event(&o, &AppEvent::Tray { id: tray_id(&o), event: TrayEvent::Activated });
        tray_event(&o, &AppEvent::Menu { id: tray_id(&o), item: Some(id) });
        assert!(o.get_named("chosen").unwrap().truthy());
        assert_eq!(o.get_named("reason").unwrap().number(), 3.);
        for event in [TrayEvent::Opened, TrayEvent::MenuShown, TrayEvent::MenuHidden] {
            tray_event(&o, &AppEvent::Tray { id: tray_id(&o), event });
        }
        assert_eq!(o.get_named("reason").unwrap().number(), 0.);
        assert_eq!(&*o.get_named("menuSaid").unwrap().text(), "show,hide,");
    }
    #[test]
    fn a_menu_closes_around_the_choice() {
        let o = qml(r#"import Qt.labs.platform as P
        P.Menu {
            id: top
            property string said
            onAboutToHide: said += "hide,"
            P.MenuItem { text: "own"; onTriggered: top.said += "own," }
            P.Menu { P.MenuItem { text: "deep"; onTriggered: top.said += "deep," } }
        }"#);
        let all = build(&o);
        let [MenuItem::Action { id: own, .. }, MenuItem::Action { children, .. }] = &all[..] else { panic!() };
        let MenuItem::Action { id: deep, .. } = &children[0] else { panic!() };
        for item in [Some(*own), Some(*deep), None] {
            o.state::<Menu>().unwrap().open.set(true);
            closed(&o, item);
        }
        assert_eq!(&*o.get_named("said").unwrap().text(), "hide,own,deep,hide,hide,");
    }
    #[test]
    fn native_menu() {
        let o = qml(r#"import Qt.labs.platform as P
        P.Menu {
            id: top
            property string said
            title: "top"
            P.MenuItemGroup { id: off; enabled: false }
            P.MenuItem { text: "copy"; shortcut: StandardKey.Copy; group: off }
            P.MenuItem { text: "gone"; visible: false }
            P.MenuSeparator {}
            P.Menu {
                title: "more"
                enabled: false
                P.MenuItem { text: "deep"; checkable: true; shortcut: "Ctrl+D"; onTriggered: top.said += "deep" + checked }
            }
        }"#);
        let all = build(&o);
        let [
            MenuItem::Action { text, enabled, shortcut, .. },
            MenuItem::Separator,
            MenuItem::Action { text: more, children, enabled: on, .. },
        ] = &all[..]
        else {
            panic!("{all:?}")
        };
        assert_eq!((text.as_str(), *enabled, shortcut.as_str()), ("copy", false, "Ctrl+C"));
        assert_eq!((more.as_str(), *on), ("more", false));
        let [MenuItem::Action { id, checked: Some(false), .. }] = &children[..] else { panic!("{children:?}") };
        dispatch(&o, *id);
        assert_eq!(o.get_named("said").unwrap().text().as_ref(), "deeptrue");
    }
    #[test]
    fn no_menu_is_in_itself() {
        let e = Engine::new(Source(
            r#"import QtQml
        import Qt.labs.platform
        Menu {
            id: outer
            Menu { id: inner; Component.onCompleted: { addMenu(outer); addItem(outer.menuItem) } }
        }"#
            .into(),
        ));
        dux_quick::register(&e);
        crate::register(&e);
        let warned = Rc::new(Cell::new(0));
        let n = warned.clone();
        e.on_warning(move |_| n.set(n.get() + 1));
        let o = e.create("file:///tmp/Test.qml").unwrap();
        assert_eq!((warned.get(), build(&o).len()), (2, 1));
        o.destroy();
        e.shut_down()
    }
}
