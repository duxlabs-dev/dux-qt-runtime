//! `Loader`: one object from a component or a url, made and replaced as asked.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::{Ending, Engine, Error, Incubator, Mode, Native, Obj, Slot, Value, WeakObj, builtin, class};

use crate::item::{
    self, Change, ITEM, has_height, has_width, is_laid_out, set_implicit_size, set_parent_item, set_size, unwatch,
};

type R = Result<Value, Error>;

class! {
    pub LOADER "Loader": ITEM, mod loader {
        state: |_| Rc::new(State::default());
        filters: State;
        fixed: ["implicitWidth", "implicitHeight"];
        props {
            ACTIVE "active": Ty::Bool => Def::Bool(true);
            SOURCE "source": Ty::Url;
            COMPONENT "sourceComponent": Ty::Component, flag::RESET | flag::COMPUTED;
            CONTENT "item": Ty::Object(""), flag::READONLY | flag::COMPUTED;
            STATUS "status": Ty::Enum("Status"), flag::READONLY;
            PROGRESS "progress": Ty::Real, flag::READONLY | flag::COMPUTED;
            ASYNC "asynchronous": Ty::Bool;
        }
        signals { LOADED "loaded"; }
        methods { "setSource" => set_source; }
        enums { "Status" { Null = 0, Ready = 1, Loading = 2, Error = 3 } }
    }
}

#[derive(Default)]
struct State {
    /// What `source` or `sourceComponent` leads to.
    component: RefCell<Option<Obj>>,
    inline: RefCell<Option<dux_engine::Recipe>>,
    inline_loaded: Cell<bool>,
    from_source: Cell<bool>,
    values: RefCell<Vec<(Rc<str>, Value)>>,
    /// Where `source` leads, which tells it as it was given.
    address: RefCell<Option<Rc<str>>>,
    content: RefCell<Option<Obj>>,
    watching: Cell<Option<u64>>,
    incubator: RefCell<Option<Incubator>>,
    sizing: Cell<bool>,
    /// The last object could not be made.
    failed: Cell<bool>,
}

fn state(o: &Obj) -> &State {
    o.state().expect("a Loader has its state")
}

fn set_source(o: &Obj, a: &[Value]) -> R {
    if a.is_empty() || a.len() > 2 {
        return Err(Error::new(
            "Unable to determine callable overload.  Candidates are:\n    setSource(QUrl)\n    \
             setSource(QUrl,QJSValue)",
        ));
    }
    let values = match a.get(1) {
        None | Some(Value::Undefined) => Vec::new(),
        Some(Value::Js(r)) => o.engine().js().entries(r),
        Some(_) => {
            o.warn("setSource: value is not an object");
            return Ok(Value::Undefined);
        }
    };
    let s = state(o);
    s.clear(o);
    *s.values.borrow_mut() = values;
    s.take_source(o, a[0].as_str().cloned().unwrap_or_default());
    Ok(Value::Undefined)
}

/// Relative to the code that gave it, or else to the document the `Loader` is in.
fn absolute(o: &Obj, url: Rc<str>, from_script: bool) -> Rc<str> {
    // When a script first references a singleton its caller is still on the stack
    // while the singleton's child loaders receive their initial sources.
    let caller = from_script.then(|| o.engine().js().caller_url()).flatten();
    match caller.or_else(|| o.ctx().map(|c| c.doc().url().clone())) {
        Some(base) if !url.is_empty() => Rc::from(dux_engine::link::resolve_url(&base, &url)),
        _ => url,
    }
}

impl State {
    fn take_source(&self, o: &Obj, url: Rc<str>) {
        let url = absolute(o, url, true);
        *self.address.borrow_mut() = Some(url.clone());
        o.unbind(loader::SOURCE, None);
        o.set_quiet(loader::SOURCE, Value::Url(url));
        o.set_quiet(loader::COMPONENT, Value::Null);
        self.from_source.set(true);
        if o.flag(loader::ACTIVE) {
            self.load(o);
        } else {
            o.announce(loader::SOURCE);
        }
    }

    fn has_source(&self, o: &Obj) -> bool {
        self.from_source.get() || self.inline.borrow().is_some() || o.obj(loader::COMPONENT).is_some()
    }

    fn load(&self, o: &Obj) {
        if !o.is_complete() {
            return;
        }
        // The inline recipe already has its declaration context. Only an
        // actual read of sourceComponent needs a Component with an identity.
        let inline = self.inline.borrow().clone();
        if self.from_source.get() {
            let given = self.address.borrow().clone();
            let url = given.unwrap_or_else(|| o.string(loader::SOURCE));
            if self.component.borrow().is_none() && !url.is_empty() {
                let c = builtin::component_from_url(o.engine(), &url, None, o.ctx().as_ref());
                *self.component.borrow_mut() = Some(c);
            }
        } else if inline.is_some() {
            self.inline_loaded.set(true);
        } else {
            *self.component.borrow_mut() = o.obj(loader::COMPONENT);
        }
        let c = self.component.borrow().clone();
        let broken = c.as_ref().and_then(builtin::component_message);
        if broken.is_some() || c.is_none() && inline.is_none() {
            if let Some(e) = broken {
                o.engine().warn(&e);
            }
            self.told(o);
            o.announce(loader::PROGRESS);
            o.announce(loader::CONTENT);
            self.values.take();
            return;
        }
        // Toggling active recreates the same source with the same initial properties.
        let (me, values) = (o.downgrade(), self.values.borrow().clone());
        let start = move || {
            let o = me.upgrade().ok_or_else(|| Error::new("The Loader is gone"))?;
            let mut m = match inline {
                Some(recipe) => dux_engine::Making::start(o.engine(), &recipe, None, Some(&o), None)?,
                None => builtin::begin(&c.expect("checked component"), None, Some(&o))?,
            };
            let made = m.root().clone();
            if is_laid_out(&made) {
                if has_width(&o) && !has_width(&made) {
                    made.set(item::item::WIDTH, o.num(item::item::WIDTH));
                }
                if has_height(&o) && !has_height(&made) {
                    made.set(item::item::HEIGHT, o.num(item::item::HEIGHT));
                }
                if state(&o).incubator.borrow().is_some() {
                    item::hide(&made, true);
                }
                set_parent_item(&made, Some(&o));
            }
            made.set_parent(Some(&o));
            builtin::initial_for(&mut m, values, o.ctx().as_ref().map(|c| c.doc().url()));
            Ok(m)
        };
        let me = o.downgrade();
        let done = move |r| {
            if let Some(o) = me.upgrade() {
                state(&o).made(&o, r);
            }
        };
        let mode = if o.flag(loader::ASYNC) { Mode::Later } else { Mode::Nested };
        if let Some(i) = o.engine().incubate_item(mode, start, done) {
            *self.incubator.borrow_mut() = Some(i);
            self.update_status(o);
        }
    }

    fn made(&self, o: &Obj, r: Result<Obj, Error>) {
        let deferred = self.incubator.take().is_some();
        let ready = r.is_ok();
        match r {
            Ok(made) => {
                *self.content.borrow_mut() = Some(made.clone());
                o.announce(loader::CONTENT);
                if is_laid_out(&made) {
                    self.watching.set(Some(item::observe(&made, item::Watch::Loader(o.downgrade()))));
                    self.fit(o, true);
                    if deferred {
                        crate::polish::reveal_loaded(&made);
                    }
                }
            }
            Err(e) => {
                o.engine().warn(&e);
                o.set_quiet(loader::SOURCE, Value::Url(Rc::from("")));
                o.announce(loader::CONTENT);
            }
        }
        self.failed.set(!ready);
        self.told(o);
        o.announce(loader::PROGRESS);
        if ready {
            o.emit(loader::LOADED, &[]);
        }
    }

    /// Announces what the content came from, and the status with it.
    fn told(&self, o: &Obj) {
        o.announce(if self.from_source.get() { loader::SOURCE } else { loader::COMPONENT });
        self.update_status(o);
    }

    fn update_status(&self, o: &Obj) {
        let failed = self.failed.get()
            || self.component.borrow().as_ref().is_some_and(|c| builtin::component_message(c).is_some());
        let status = if !o.flag(loader::ACTIVE) {
            0.0
        } else if failed {
            3.0
        } else if self.incubator.borrow().is_some() {
            2.0
        } else if self.content.borrow().is_some() {
            1.0
        } else {
            0.0
        };
        o.set(loader::STATUS, status);
    }

    /// Lets go of the content. Its replacement comes after.
    fn drop_content(&self) {
        let i = self.incubator.take();
        if let Some(i) = i {
            i.cancel();
        }
        let content = self.content.borrow().clone();
        if let Some(c) = content {
            if let Some(id) = self.watching.take() {
                unwatch(&c, id);
            }
            // During Component.onDestruction even outside bindings can
            // still read loader.item. A handler may install a replacement.
            c.retire_as(Ending::Component);
            self.content.borrow_mut().take_if(|current| *current == c);
            if is_laid_out(&c) {
                set_parent_item(&c, None);
            }
        }
    }

    fn clear(&self, o: &Obj) {
        self.inline.take();
        self.inline_loaded.set(false);
        self.values.take();
        self.address.take();
        self.drop_content();
        self.component.take();
        self.failed.set(false);
        o.set_quiet(loader::SOURCE, Value::Url(Rc::from("")));
    }

    /// A `Loader` with a size of its own gives it to the content. Without one it takes the content's.
    fn fit(&self, o: &Obj, own_changed: bool) {
        let Some(c) = self.content.borrow().clone().filter(is_laid_out) else { return };
        let (wide, high) = (has_width(o), has_height(o));
        let (w, h) = (o.num(item::item::WIDTH), o.num(item::item::HEIGHT));
        if own_changed {
            // The content's own bindings of the sizes it gets end, as on Qt.
            if wide {
                c.unbind(item::item::WIDTH, None);
            }
            if high {
                c.unbind(item::item::HEIGHT, None);
            }
            match (wide, high) {
                (true, true) => set_size(&c, w, h),
                (true, false) => c.set(item::item::WIDTH, w),
                (false, true) => c.set(item::item::HEIGHT, h),
                (false, false) => {}
            }
        }
        if self.sizing.replace(true) {
            return;
        }
        let w = c.num(if wide { item::item::IMPLICIT_WIDTH } else { item::item::WIDTH });
        let h = c.num(if high { item::item::IMPLICIT_HEIGHT } else { item::item::HEIGHT });
        set_implicit_size(o, w, h);
        self.sizing.set(false);
    }
}

pub(crate) fn content_changed(me: &WeakObj, c: Change) {
    let Some(o) = me.upgrade() else { return };
    match c {
        Change::Geometry(_) | Change::ImplicitWidth | Change::ImplicitHeight => state(&o).fit(&o, false),
        Change::Destroyed => {
            state(&o).content.take();
            state(&o).watching.take();
            o.announce(loader::CONTENT);
        }
        _ => {}
    }
}

impl Native for State {
    dux_engine::renew!();

    fn begin(&self, o: &Obj) {
        crate::focus::set_scope(o);
    }

    fn init_component(&self, o: &Obj, slot: Slot, recipe: &dux_engine::Recipe) -> bool {
        if slot != loader::COMPONENT || o.is_complete() || self.from_source.get() || o.stored_obj(slot).is_some() {
            return false;
        }
        o.unbind(slot, None);
        self.inline.replace(Some(recipe.clone()));
        o.announce(slot);
        true
    }

    dux_engine::filter_slots! {
        |self, o, slot, value| {
            loader::SOURCE | loader::COMPONENT => {
                let mut value = value;
                if slot == loader::SOURCE {
                    value = Value::Url(value.as_str().cloned().unwrap_or_default());
                    if o.get(slot).same(&value) {
                        return None;
                    }
                    self.clear(o);
                    o.set_quiet(loader::COMPONENT, Value::Null);
                    self.from_source.set(true);
                    let url = value.as_str().cloned().unwrap_or_default();
                    *self.address.borrow_mut() = Some(absolute(o, url, o.is_complete()));
                } else {
                    // Without one, whatever the source gave goes too.
                    let sourced = self.from_source.get() && self.component.borrow().is_some();
                    if o.get(slot).same(&value) && !sourced {
                        return None;
                    }
                    self.clear(o);
                    self.from_source.set(false);
                }
                o.set_quiet(slot, value);
                if o.flag(loader::ACTIVE) && o.is_complete() {
                    self.load(o);
                } else {
                    o.announce(slot);
                }
                return None;
            }
        }
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        if slot == loader::COMPONENT {
            o.set(slot, Value::Null);
        }
        slot == loader::COMPONENT
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            loader::ACTIVE if o.is_complete() => {
                if o.flag(loader::ACTIVE) {
                    if self.has_source(o) {
                        self.load(o);
                    }
                } else {
                    let had = self.content.borrow().is_some();
                    self.drop_content();
                    if had {
                        o.announce(loader::CONTENT);
                    }
                    self.update_status(o);
                }
            }
            // One that was to be made between events is needed now.
            loader::ASYNC if !o.flag(loader::ASYNC) => {
                let i = self.incubator.borrow().clone();
                if let Some(i) = i.filter(|_| o.is_complete()) {
                    i.force();
                }
            }
            item::item::WIDTH | item::item::HEIGHT => self.fit(o, true),
            _ => {}
        }
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        match slot {
            loader::COMPONENT if self.from_source.get() => Value::object(self.component.borrow().clone()),
            loader::COMPONENT => {
                // Keep one identity across activation and replacement. The
                // wrapper belongs to the loader even when QML holds a copy.
                if let Some(recipe) = self.inline.take() {
                    let c = builtin::component(o.engine(), recipe, Some(o));
                    o.set_quiet(slot, c.clone());
                    return c.into();
                }
                Value::object(o.stored_obj(slot))
            }
            loader::CONTENT => Value::object(self.content.borrow().clone()),
            loader::PROGRESS => {
                let on =
                    self.inline_loaded.get() || self.content.borrow().is_some() || self.component.borrow().is_some();
                Value::from(f64::from(u8::from(on)))
            }
            _ => Value::Undefined,
        }
    }

    fn complete(&self, o: &Obj) {
        if o.flag(loader::ACTIVE) && self.has_source(o) {
            self.load(o);
        }
    }

    fn destroyed(&self, _: &Obj) {
        self.inline.take();
        let i = self.incubator.take();
        if let Some(i) = i {
            i.cancel();
        }
        self.content.take();
        self.component.take();
        self.values.take();
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Loader", &LOADER)]);
}

#[cfg(test)]
struct Files(&'static [(&'static str, &'static str)]);

#[cfg(test)]
impl dux_engine::Source for Files {
    fn unit(&self, url: &str) -> Result<std::sync::Arc<dux_qml::unit::Unit>, Vec<Error>> {
        let Some((_, code)) = self.0.iter().find(|(at, _)| *at == url) else { panic!("unexpected loader URL {url}") };
        Ok(std::sync::Arc::new(dux_qml::compile(url, code).unwrap()))
    }
}

#[test]
fn lazy_singletons_resolve_loader_sources_locally() {
    let engine = Engine::new(Files(&[
        ("file:///Main.qml", "import QtQuick\nimport Helpers\nItem { property int result: Service.item.width }"),
        ("file:///helpers/Child.qml", "import QtQuick\nItem { width: 23 }"),
    ]));
    crate::register(&engine);
    engine.register_embedded(
        "Helpers",
        "Service",
        "file:///helpers/Service.qml",
        "pragma Singleton\nimport QtQuick\nLoader { source: 'Child.qml' }",
    );
    engine.on_warning(|w| panic!("{w}"));
    let root = engine.create("file:///Main.qml").unwrap();
    assert_eq!(root.get_named("result").unwrap().number(), 23.);
    root.destroy();
    engine.shut_down();
}

#[test]
fn reactivating_a_loader_reuses_set_source_properties() {
    let engine = Engine::new(Files(&[
        ("file:///Child.qml", "import QtQuick\nItem { required property int test }"),
        (
            "file:///Main.qml",
            r#"import QtQuick
                    Loader {
                        active: false
                        Component.onCompleted: {
                            setSource("Child.qml", {test:42})
                            active = true
                            active = false
                            active = true
                        }
                    }"#,
        ),
    ]));
    crate::register(&engine);
    engine.on_warning(|w| panic!("{w}"));
    let root = engine.create("file:///Main.qml").unwrap();
    assert_eq!(root.obj(loader::CONTENT).unwrap().get_named("test").unwrap().number(), 42.);
    root.destroy();
    engine.shut_down();
}

#[test]
fn a_loaded_url_has_a_source_component() {
    let o = crate::fixture::create(
        "import QtQuick
        Loader {
            asynchronous: true
            readonly property bool failed: active && (status === Loader.Error || sourceComponent === null)
        }",
    );
    o.set(loader::SOURCE, Value::Url("Child.qml".into()));
    o.set(loader::ASYNC, false);
    assert_eq!(o.num(loader::STATUS), 1.);
    assert!(!o.get_named("failed").unwrap().truthy());
    let component = o.obj(loader::COMPONENT).unwrap();
    o.set(loader::ACTIVE, false);
    o.set(loader::ACTIVE, true);
    assert_eq!(o.obj(loader::COMPONENT), Some(component));
    o.set(loader::SOURCE, Value::Url("".into()));
    assert!(o.obj(loader::COMPONENT).is_none());
}

#[test]
fn inactive_inline_factory_is_wrapped_only_on_demand() {
    let o = crate::fixture::create("import QtQuick\nLoader { active: false; sourceComponent: Item {} }");
    assert!(o.stored_obj(loader::COMPONENT).is_none());
    let component = o.obj(loader::COMPONENT).unwrap();
    assert_eq!(o.obj(loader::COMPONENT), Some(component.clone()));
    o.set(loader::ACTIVE, true);
    assert!(o.obj(loader::CONTENT).is_some());
    assert_eq!(o.obj(loader::COMPONENT), Some(component));
}

#[test]
fn active_inline_loader_needs_no_component_until_read() {
    let o = crate::fixture::create("import QtQuick\nLoader { visible: false; sourceComponent: Item {} }");
    let first = o.obj(loader::CONTENT).unwrap();
    o.set(loader::ACTIVE, false);
    assert_eq!(o.num(loader::PROGRESS), 1.);
    o.set(loader::ACTIVE, true);
    assert_ne!(o.obj(loader::CONTENT), Some(first));
    assert!(o.stored_obj(loader::COMPONENT).is_none());
    let c = o.obj(loader::COMPONENT).unwrap();
    assert_eq!(o.obj(loader::COMPONENT), Some(c));
}

/// The sizes are Qt's.
#[test]
fn a_loaders_size_ends_the_items_binding_of_it() {
    let root = crate::fixture::create(
        "import QtQuick
Item {
            id: root
            width: 473; height: 266
            component High: Item { height: width * 0.625 }
            component Wide: Item { width: height * 2 }
            Loader { anchors.fill: parent; sourceComponent: Component { High {} } }
            Loader { anchors.fill: parent; sourceComponent: Component { Wide {} } }
            Loader { width: root.width; sourceComponent: Component { High {} } }
            Loader { height: root.height; sourceComponent: Component { Wide {} } }
        }",
    );
    let sizes = || {
        let size = |l: &Obj| {
            let c = state(l).content.borrow().clone().unwrap();
            (c.num(item::item::WIDTH), c.num(item::item::HEIGHT))
        };
        item::children(&root).iter().map(size).collect::<Vec<_>>()
    };
    let expected = |w, h| vec![(w, h), (w, h), (w, w * 0.625), (h * 2., h)];
    assert_eq!(sizes(), expected(473., 266.));
    set_size(&root, 300., 169.);
    assert_eq!(sizes(), expected(300., 169.));
    root.set(item::item::WIDTH, 200.);
    assert_eq!(sizes(), expected(200., 169.));
    root.set(item::item::HEIGHT, 50.);
    assert_eq!(sizes(), expected(200., 50.));
}

#[test]
fn an_incubating_item_does_not_paint_before_its_loader_has_a_size() {
    let o = crate::fixture::create(
        r#"import QtQuick
        Loader {
            id: loader
            width: 120
            asynchronous: true
            sourceComponent: Rectangle {
                height: 40
                Component.onCompleted: loader.objectName = "built"
            }
        }"#,
    );
    o.on(item::changed(builtin::qt_object::OBJECT_NAME), |loader, _| {
        assert_eq!(loader.num(loader::STATUS), 2.);
        assert_eq!(loader.num(item::item::HEIGHT), 0.);
        assert!(item::children(loader)[0].flag(item::item::VISIBLE));
        assert!(item::tree(loader).cmds.is_empty());
    });
    o.set(loader::ASYNC, false);
    assert_eq!(&*o.string(builtin::qt_object::OBJECT_NAME), "built");
    assert_eq!(o.num(loader::STATUS), 1.);
    assert_eq!(o.num(item::item::HEIGHT), 40.);
    assert!(!item::tree(&o).cmds.is_empty());
}

#[test]
fn an_incubating_item_does_not_take_a_press_from_the_row_behind_it() {
    use dux_scene::{Button, InputEvent, Modifiers, Point, Size};

    let w = crate::fixture::create(
        r#"import QtQuick
        Window {
            id: win
            property string hits: ""
            property alias panel: panel
            MouseArea { width: 100; height: 100; onPressed: win.hits += "back" }
            Column {
                Item { width: 100; height: 100 }
                Loader {
                    id: panel
                    asynchronous: true
                    sourceComponent: Item {
                        width: 100
                        height: 100
                        MouseArea { width: 100; height: 100; onPressed: win.hits += "front" }
                        Component.onCompleted: panel.objectName = "built"
                    }
                }
            }
        }"#,
    );
    let scene = crate::window::scene_of(&w).unwrap();
    scene.set_size(Size::new(100., 200.));
    scene.advance(std::time::Instant::now());
    let panel = w.get_named("panel").unwrap().as_object().unwrap();
    let click = |scene: &crate::scene::Scene, time_ms, y| {
        let pos = Point::new(25., y);
        let button = Button::LEFT;
        let modifiers = Modifiers(0);
        scene.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms });
        scene.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms: time_ms + 1 });
    };
    let during = scene.downgrade();
    panel.on(item::changed(builtin::qt_object::OBJECT_NAME), move |panel, _| {
        assert_eq!(panel.num(loader::STATUS), 2.);
        click(&during.upgrade().unwrap(), 10, 25.);
    });
    panel.set(loader::ASYNC, false);
    click(&scene, 600, 25.);
    scene.advance(std::time::Instant::now());
    click(&scene, 1200, 125.);
    assert_eq!(&*w.get_named("hits").unwrap().text(), "backbackfront");
}

#[test]
fn an_async_bar_reveals_its_rows_after_their_loaders_finish() {
    let o = crate::fixture::create(
        r#"import QtQuick
        Loader {
            id: root
            asynchronous: true
            property string atAdd: ""
            property bool revealed: false
            sourceComponent: Item {
                id: bar
                property int revision: 0
                opacity: {
                    bar.revision
                    for (let i = 0; i < rows.count; ++i) {
                        if (rows.itemAt(i)?.inner.status !== Loader.Ready) return 0
                    }
                    return rows.count === 3 ? 1 : 0
                }
                Connections {
                    target: rows
                    function onItemAdded(index, row) {
                        root.atAdd += row.inner.status
                        bar.revision++
                    }
                }
                Repeater {
                    id: rows
                    model: 3
                    delegate: Item {
                        property alias inner: inner
                        Loader { id: inner; sourceComponent: Item {} }
                    }
                }
            }
            onLoaded: revealed = item.opacity === 1
        }"#,
    );
    o.engine().incubate_until(std::time::Instant::now() + std::time::Duration::from_secs(1));
    assert!(o.get_named("revealed").unwrap().truthy());
    assert_eq!(o.get_named("atAdd").unwrap().to_string(), "222");
}
