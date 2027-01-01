// Ported from dux-qt-runtime (LGPL-3.0-only).
use crate::services::child;
use crate::*;
use dux_engine::WeakObj;
use dux_quick::host::Host;
use dux_scene::{AppEvent, MenuItem, MenuPlace, Point};
use geometry::{ENTRY, OPENER, entry, handle, menu, opener};
use std::collections::BTreeMap;

pub fn register(e: &Engine) {
    e.register(
        "Quickshell.Services.SystemTray",
        &[],
        &[("SystemTray", &TRAY), ("SystemTrayItem", &ITEM), ("Status", &STATUS), ("Category", &CATEGORY)],
    );
}
class! {
    STATUS "Status", mod status {
        kind: Kind::Abstract("enum");
        enums {
            "Enum" {
                Passive = 0,
                Active = 1,
                NeedsAttention = 2,
            }
        }
    }
}
class! {
    CATEGORY "Category", mod category {
        kind: Kind::Abstract("enum");
        enums {
            "Enum" {
                Hardware = 0,
                SystemServices = 1,
                ApplicationStatus = 2,
                Communications = 3,
            }
        }
    }
}
class! {
    TRAY "SystemTray", mod tray {
        qt: "SystemTray";
        kind: Kind::Singleton;
        state: |_| Rc::new(Watcher);
        props {
            ITEMS "items": Ty::Object("ObjectModel"), flag::CONSTANT | flag::READONLY;
        }
    }
}
class! {
    ITEM "SystemTrayItem", mod item {
        qt: "qs::service::sni::StatusNotifierItem";
        kind: Kind::Abstract("use SystemTray.items");
        state: |_| Rc::new(Item::default());
        props {
            ID "id": Ty::String, flag::READONLY;
            TITLE "title": Ty::String, flag::READONLY;
            STATUS "status": Ty::Int, flag::READONLY;
            CATEGORY "category": Ty::Int, flag::READONLY;
            ICON "icon": Ty::String, flag::READONLY;
            TOOLTIP "tooltipTitle": Ty::String, flag::READONLY;
            DESCRIPTION "tooltipDescription": Ty::String, flag::READONLY;
            HAS_MENU "hasMenu": Ty::Bool, flag::READONLY;
            MENU "menu": Ty::Object("QsMenuHandle"), flag::READONLY;
            ONLY "onlyMenu": Ty::Bool, flag::READONLY;
        }
        signals {
            READY "ready";
        }
        methods {
            "activate" => |o, a| invoke(o, "activate", a);
            "secondaryActivate" => |o, a| invoke(o, "secondaryActivate", a);
            "scroll" => |o, a| invoke(o, "scroll", a);
            "display" => display;
        }
    }
}
struct Watcher;
impl Native for Watcher {
    fn begin(&self, o: &Obj) {
        o.set_quiet(tray::ITEMS, child(o, &models::OBJECT));
        #[cfg(target_os = "linux")]
        {
            let e = o.engine();
            let _ = e.singleton(&e.native_type(&GLOBAL));
            let (env, log) = super::environment(o);
            e.provided_or(|| Tray::start(&env, &log, e.waker()));
            e.on_poll(poll)
        }
    }
}
#[derive(Default)]
struct Item {
    entries: RefCell<BTreeMap<i32, Obj>>,
    #[cfg(target_os = "linux")]
    address: RefCell<String>,
    #[cfg(target_os = "linux")]
    data: RefCell<TrayItem>,
}
impl Native for Item {}
#[derive(Default)]
pub(crate) struct Entry {
    id: Cell<i32>,
    views: Cell<usize>,
    children: RefCell<Vec<i32>>,
    #[cfg(target_os = "linux")]
    data: RefCell<MenuEntry>,
}
impl Native for Entry {}

fn children(o: &Obj) -> Vec<Obj> {
    let Some(p) = o.parent() else { return Vec::new() };
    let Some(item) = p.state::<Item>() else { return Vec::new() };
    let entries = item.entries.borrow();
    o.state::<Entry>().unwrap().children.borrow().iter().filter_map(|id| entries.get(id).cloned()).collect()
}
fn invoke(o: &Obj, name: &str, a: &[Value]) -> Result<Value, Error> {
    #[cfg(target_os = "linux")]
    if let Some(s) = o.engine().provided::<Tray>() {
        let address = o.state::<Item>().unwrap().address.borrow();
        match name {
            "activate" => {
                let (tray, address) = (s.clone(), address.clone());
                crate::activation_token(o.engine(), move |token| tray.activate(&address, token.as_deref()));
            }
            "secondaryActivate" => s.secondary_activate(&address),
            "scroll" => s.scroll(&address, arg(a, 0).number() as i32, arg(a, 1).truthy()),
            _ => (),
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (o, name, a);
    Ok(Value::Undefined)
}
pub(crate) fn update_layout(o: &Obj, _: &[Value]) -> Result<Value, Error> {
    #[cfg(target_os = "linux")]
    if let Some(tray) = o.engine().provided::<Tray>()
        && let Some(item) = o.parent()
    {
        let address = item.state::<Item>().unwrap().address.borrow();
        tray.update_layout(&address, o.state::<Entry>().unwrap().id.get());
    }
    #[cfg(not(target_os = "linux"))]
    let _ = o;
    Ok(Value::Undefined)
}
fn subscribe(o: &Obj, on: bool) {
    let entry = o.state::<Entry>().unwrap();
    let before = entry.views.get();
    let after = if on { before + 1 } else { before - 1 };
    entry.views.set(after);
    if before > 0 && after > 0 {
        return;
    }
    #[cfg(target_os = "linux")]
    if entry.id.get() == 0
        && let Some(s) = o.engine().provided::<Tray>()
        && let Some(p) = o.parent()
    {
        let address = p.state::<Item>().unwrap().address.borrow();
        if on {
            s.open_menu(&address);
            return;
        }
        o.emit(entry::CLOSE, &[]);
        s.close_menu(&address);
        return;
    }
    o.emit(if on { entry::OPEN } else { entry::CLOSE }, &[])
}

#[derive(Default)]
pub(crate) struct View {
    current: RefCell<Option<(WeakObj, u64)>>,
    place: RefCell<Option<MenuPlace>>,
    popup: Cell<Option<u64>>,
}
impl Native for View {
    fn begin(&self, o: &Obj) {
        if o.is_class(&OPENER) {
            o.set_quiet(opener::CHILDREN, child(o, &models::OBJECT))
        } else if let Some(host) = o.engine().provided::<Host>() {
            host.on_event_of(o, |o, event| {
                if let AppEvent::Menu { id, item } = event
                    && o.state::<View>().unwrap().popup.get() == Some(*id)
                {
                    if let Some(selected) = item
                        && let Some(root) = o.obj(menu::MENU)
                        && let Some(p) = root.parent()
                        && let Some(item) = p.state::<Item>()
                    {
                        let action = item.entries.borrow().get(&(*selected as i32)).cloned();
                        if let Some(action) = action {
                            action.emit(entry::TRIGGERED, &[])
                        }
                    }
                    let _ = close(o, &[]);
                }
            })
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if o.is_class(&OPENER) {
            if s == opener::MENU {
                self.bind(o, o.obj(s))
            }
        } else if s == menu::MENU {
            let _ = close(o, &[]);
        }
    }
    fn leaving(&self, _: &Obj) {
        self.clear()
    }
}
impl View {
    fn clear(&self) {
        if let Some((w, id)) = self.current.take()
            && let Some(old) = w.upgrade()
        {
            old.disconnect(id);
            subscribe(&old, false)
        }
    }
    fn bind(&self, o: &Obj, root: Option<Obj>) {
        self.clear();
        if let Some(root) = root.filter(|v| v.is_class(&ENTRY)) {
            let weak = o.downgrade();
            let id = root.on(handle::MENU, move |_, _| {
                if let Some(o) = weak.upgrade() {
                    refresh(&o)
                }
            });
            self.current.replace(Some((root.downgrade(), id)));
            subscribe(&root, true);
        }
        refresh(o)
    }
}
fn build(o: &Obj, depth: u8) -> Vec<MenuItem> {
    if depth > 32 {
        return Vec::new();
    }
    children(o)
        .iter()
        .map(|e| {
            if e.flag(entry::SEP) {
                return MenuItem::Separator;
            }
            MenuItem::Action {
                id: e.state::<Entry>().unwrap().id.get() as u64,
                text: e.string(entry::TEXT).to_string(),
                enabled: e.flag(entry::ENABLED),
                checked: (e.num(entry::TYPE) != 0.).then(|| e.num(entry::CHECK) == 2.),
                shortcut: String::new(),
                children: build(e, depth + 1),
            }
        })
        .collect()
}
fn refresh(o: &Obj) {
    let view = o.state::<View>().unwrap();
    let root = view.current.borrow().as_ref().and_then(|(w, _)| w.upgrade());
    if o.is_class(&OPENER) {
        if let Some(model) = o.obj(opener::CHILDREN) {
            let items: Vec<Value> = root.iter().flat_map(children).map(Value::from).collect();
            model.set(crate::models::object::VALUES, items)
        }
    } else if let Some(root) = root
        && view.popup.get().is_none()
        && let Some(p) = &config(o).platform
    {
        let items = build(&root, 0);
        if !items.is_empty() {
            let id = dux_quick::host::platform_id();
            view.popup.set(Some(id));
            p.popup_menu(id, items, view.place.take().unwrap_or(MenuPlace::Pointer));
            o.set(menu::VISIBLE, true);
            o.emit(menu::OPEN, &[])
        }
    }
}
pub(crate) fn open(o: &Obj, _: &[Value]) -> Result<Value, Error> {
    let v = o.state::<View>().unwrap();
    if let Some(root) = o.obj(menu::MENU)
        && v.current.borrow().is_none()
    {
        if let Some(a) = o.group(menu::ANCHOR)
            && let Some(w) = a.obj(geometry::anchor::WINDOW).as_ref().and_then(window::handle)
        {
            let rect = geometry::popup_anchor(&a).rect;
            v.place.replace(Some(MenuPlace::Window { window: w, at: Point::new(rect.x, rect.bottom()) }));
        }
        v.bind(o, Some(root))
    }
    Ok(Value::Undefined)
}
pub(crate) fn close(o: &Obj, _: &[Value]) -> Result<Value, Error> {
    let v = o.state::<View>().unwrap();
    v.popup.set(None);
    v.place.take();
    v.clear();
    if o.flag(menu::VISIBLE) {
        o.set(menu::VISIBLE, false);
        o.emit(menu::CLOSE, &[])
    }
    Ok(Value::Undefined)
}
pub(crate) fn display(o: &Obj, a: &[Value]) -> Result<Value, Error> {
    let Some(root) = (if o.is_class(&ITEM) { o.obj(item::MENU) } else { Some(o.clone()) }) else {
        return Ok(Value::Undefined);
    };
    let view = child(o, &geometry::MENU);
    view.set(menu::MENU, root);
    if let Some(w) = arg(a, 0).as_object().as_ref().and_then(window::handle) {
        view.state::<View>()
            .unwrap()
            .place
            .replace(Some(MenuPlace::Window { window: w, at: Point::new(arg(a, 1).number(), arg(a, 2).number()) }));
    }
    view.on(menu::CLOSE, |v, _| v.destroy_later());
    open(&view, &[])
}

#[cfg(target_os = "linux")]
use dux_services::tray::{MenuEntry, Tray, TrayItem};
#[cfg(target_os = "linux")]
use linux::poll;
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::services::pictures;
    use dux_services::tray::{MenuIcon, TrayEvent, TrayIcon};
    pub(crate) fn poll(e: &Engine) {
        if let Some(s) = e.provided::<Tray>()
            && let Ok(o) = e.singleton(&e.native_type(&TRAY))
            && let Some(m) = o.obj(tray::ITEMS)
        {
            for event in s.drain() {
                let m = m.clone();
                e.later(move || update(&m, event))
            }
        }
    }
    fn entry(o: &Obj, id: i32) -> Obj {
        let item = o.state::<Item>().unwrap();
        if let Some(e) = item.entries.borrow().get(&id) {
            return e.clone();
        }
        let e = child(o, &ENTRY);
        e.state::<Entry>().unwrap().id.set(id);
        for signal in [entry::OPEN, entry::CLOSE, entry::TRIGGERED] {
            e.on(signal, move |e, _| {
                if let Some(s) = e.engine().provided::<Tray>()
                    && let Some(o) = e.parent()
                {
                    let key = o.state::<Item>().unwrap().address.borrow();
                    match signal {
                        entry::OPEN => s.entry_opened(&key, id),
                        entry::CLOSE => s.entry_closed(&key, id),
                        _ => s.entry_triggered(&key, id),
                    }
                }
            });
        }
        item.entries.borrow_mut().insert(id, e.clone());
        e
    }
    fn publish_entry(e: &Obj, new_icon: bool) {
        let state = e.state::<Entry>().unwrap();
        let d = state.data.borrow().clone();
        state.children.replace(d.children);
        if new_icon && !matches!(d.icon, MenuIcon::Png(_)) {
            pictures::clear(e, entry::ICON);
        }
        let icon = match d.icon {
            MenuIcon::Url(v) => v,
            MenuIcon::Png(_) if !new_icon => e.get(entry::ICON).text().to_string(),
            MenuIcon::Png(p) => pictures::png(e, entry::ICON, p),
            MenuIcon::None => String::new(),
        };
        e.set_together(&[
            (entry::SEP, d.is_separator.into()),
            (entry::ENABLED, d.enabled.into()),
            (entry::TEXT, d.text.into()),
            (entry::ICON, icon.into()),
            (entry::TYPE, (d.button_type as i32).into()),
            (entry::CHECK, (d.check_state as i32).into()),
            (entry::CHILDREN, d.has_children.into()),
        ]);
        e.emit(handle::MENU, &[])
    }
    fn publish(o: &Obj, new_icon: bool) {
        let d = o.state::<Item>().unwrap().data.borrow().clone();
        if new_icon && !matches!(d.icon, TrayIcon::Drawn(..)) {
            pictures::clear(o, item::ICON);
        }
        let icon = match d.icon {
            TrayIcon::Url(url) => url,
            TrayIcon::Drawn(..) if !new_icon => o.get(item::ICON).text().to_string(),
            TrayIcon::Drawn(base, overlay) => pictures::tray(o, item::ICON, base, overlay),
            _ => String::new(),
        };
        o.set_together(&[
            (item::ID, d.id.into()),
            (item::TITLE, d.title.into()),
            (item::STATUS, (d.status as i32).into()),
            (item::CATEGORY, (d.category as i32).into()),
            (item::TOOLTIP, d.tooltip_title.into()),
            (item::DESCRIPTION, d.tooltip_description.into()),
            (item::ICON, icon.into()),
            (item::HAS_MENU, d.has_menu.into()),
            (item::ONLY, d.only_menu.into()),
            (item::MENU, d.has_menu.then(|| entry(o, 0)).into()),
        ]);
    }
    fn update(model: &Obj, event: TrayEvent) {
        use TrayEvent::*;
        let items = values(model, &model.get(crate::models::object::VALUES));
        let objects = items.iter().filter_map(Value::as_object).collect::<Vec<_>>();
        let find = |key: &str| objects.iter().find(|o| *o.state::<Item>().unwrap().address.borrow() == key);
        match event {
            ItemAdded(key, data) => {
                let o = child(model, &ITEM);
                let s = o.state::<Item>().unwrap();
                s.address.replace(key);
                let pos = {
                    let all = objects.iter().map(|o| o.state::<Item>().unwrap().data.borrow()).collect::<Vec<_>>();
                    data.insert_position(&all.iter().map(|d| &**d).collect::<Vec<_>>())
                };
                s.data.replace(*data);
                publish(&o, true);
                crate::services::update_model(model, &o, Some(pos));
                o.emit(item::READY, &[])
            }
            ItemChanged(key, change) => {
                if let Some(o) = find(&key) {
                    let icon = matches!(change, dux_services::tray::TrayItemChange::Icon(_));
                    o.state::<Item>().unwrap().data.borrow_mut().apply(change);
                    publish(o, icon)
                }
            }
            ItemRemoved(key) => {
                if let Some(o) = find(&key) {
                    crate::services::update_model(model, o, None);
                    o.destroy_later()
                }
            }
            EntryAdded(key, id, data) => {
                if let Some(o) = find(&key) {
                    let e = entry(o, id);
                    e.state::<Entry>().unwrap().data.replace(*data);
                    publish_entry(&e, true)
                }
            }
            EntryChanged(key, id, change) => {
                if let Some(o) = find(&key) {
                    let e = entry(o, id);
                    let icon = matches!(change, dux_services::tray::MenuEntryChange::Icon(_));
                    e.state::<Entry>().unwrap().data.borrow_mut().apply(change);
                    publish_entry(&e, icon)
                }
            }
            EntryRemoved(key, id) => {
                if let Some(o) = find(&key) {
                    let e = o.state::<Item>().unwrap().entries.borrow_mut().remove(&id);
                    if let Some(e) = e {
                        e.destroy_later()
                    }
                }
            }
            MenuRemoved(key) => {
                if let Some(o) = find(&key) {
                    let old = o.state::<Item>().unwrap().entries.take();
                    for (id, e) in old {
                        if id == 0 {
                            o.state::<Item>().unwrap().entries.borrow_mut().insert(0, e.clone());
                            e.state::<Entry>().unwrap().data.replace(MenuEntry::default());
                            publish_entry(&e, true)
                        } else {
                            e.destroy_later()
                        }
                    }
                }
            }
            LayoutUpdated(key, id) => {
                if let Some(o) = find(&key) {
                    entry(o, id).emit(handle::MENU, &[])
                }
            }
            MenuAdded(key) => {
                if let Some(o) = find(&key) {
                    entry(o, 0).emit(entry::OPEN, &[])
                }
            }
        }
    }
    #[test]
    fn named_icons_release_the_previous_pixels() {
        use dux_services::tray::IconSource;
        use std::sync::Arc;

        let root = crate::tests::qml("Scope {}");
        let o = child(&root, &ITEM);
        let state = o.state::<Item>().unwrap();
        let pixels = Arc::new(vec![dux_services::quantizer::Image::default()]);
        let weak = Arc::downgrade(&pixels);
        state.data.borrow_mut().icon = TrayIcon::Drawn(IconSource::Pixmaps(pixels), None);
        publish(&o, true);
        let before = o.string(item::ICON);
        publish(&o, false);
        assert_eq!(o.string(item::ICON), before);
        state.data.borrow_mut().icon = TrayIcon::Url("image://icon/mail".into());
        publish(&o, true);
        assert!(weak.upgrade().is_none());

        let e = entry(&o, 1);
        let state = e.state::<Entry>().unwrap();
        let png = Arc::new(vec![1, 2, 3]);
        let weak = Arc::downgrade(&png);
        state.data.borrow_mut().icon = MenuIcon::Png(png);
        publish_entry(&e, true);
        state.data.borrow_mut().icon = MenuIcon::None;
        publish_entry(&e, true);
        assert!(weak.upgrade().is_none());
    }
    #[test]
    fn submenu_stays_open_until_the_last_view_leaves() {
        let first = crate::tests::qml("QsMenuOpener {}");
        let second = Obj::of(first.engine(), &OPENER);
        let item = Obj::of(first.engine(), &ITEM);
        let submenu = entry(&item, 2);
        let events = Rc::new(RefCell::new(Vec::new()));
        for signal in [entry::OPEN, entry::CLOSE] {
            let events = events.clone();
            submenu.on(signal, move |_, _| events.borrow_mut().push(signal));
        }
        first.set(opener::MENU, submenu.clone());
        second.set(opener::MENU, submenu.clone());
        first.set(opener::MENU, Value::Null);
        assert_eq!(*events.borrow(), [entry::OPEN]);
        second.set(opener::MENU, Value::Null);
        first.set(opener::MENU, submenu);
        assert_eq!(*events.borrow(), [entry::OPEN, entry::CLOSE, entry::OPEN]);
    }

    #[test]
    fn a_menu_that_grows_is_listed_once() {
        use TrayEvent::*;
        use dux_services::tray::MenuEntryChange;
        let view = crate::tests::qml("QsMenuOpener {}");
        let e = view.engine();
        let model = e.singleton(&e.native_type(&TRAY)).unwrap().obj(tray::ITEMS).unwrap();
        update(&model, ItemAdded("app".into(), Box::new(TrayItem { has_menu: true, ..Default::default() })));
        let item = values(&model, &model.get(crate::models::object::VALUES))[0].as_object().unwrap();
        let root = entry(&item, 0);
        view.set(opener::MENU, root.clone());
        let told = Rc::new(Cell::new(0));
        let own = told.clone();
        root.on(handle::MENU, move |_, _| own.set(own.get() + 1));
        let shown = || {
            let list = view.obj(opener::CHILDREN).unwrap().get(crate::models::object::VALUES);
            values(&view, &list).iter().map(|v| v.as_object().unwrap().state::<Entry>().unwrap().id.get()).collect()
        };
        for id in 1..=100 {
            update(&model, EntryAdded("app".into(), id, Box::default()));
        }
        assert_eq!((told.get(), shown()), (0, Vec::new()));
        update(&model, EntryChanged("app".into(), 0, MenuEntryChange::Children((1..=100).collect())));
        assert_eq!((told.get(), shown()), (1, (1..=100).collect()));
    }

    #[test]
    fn tray_menu() {
        use TrayEvent::*;
        let view = crate::tests::qml(
            r#"import Quickshell.Services.SystemTray
        QsMenuOpener {
            menu: SystemTray.items.values[0]?.menu ?? null
            property string first: children.values[0]?.text ?? ""
        }"#,
        );
        let e = view.engine();
        let model = e.singleton(&e.native_type(&TRAY)).unwrap().obj(tray::ITEMS).unwrap();
        let data = TrayItem { has_menu: true, ..Default::default() };
        update(&model, ItemAdded("app".into(), Box::new(data)));
        let leaf = MenuEntry { text: "Quit".into(), ..Default::default() };
        let root = MenuEntry { children: vec![4], ..Default::default() };
        update(&model, EntryAdded("app".into(), 4, Box::new(leaf)));
        update(&model, EntryAdded("app".into(), 0, Box::new(root)));
        assert_eq!(view.get_named("first").unwrap().text().as_ref(), "Quit");
        update(&model, ItemRemoved("app".into()));
        assert!(view.get_named("first").unwrap().text().is_empty());
    }
}
