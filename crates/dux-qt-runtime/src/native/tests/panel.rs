use super::*;
use crate::{App, url_of};
use dux_engine::WeakObj;
use dux_scene::{Platform, WindowEvent};
use std::fs;

class! {
    STRIP "Strip": ITEM, mod strip {
        state: |_| Mount::<Strip>::create();
        props {
            THEME "theme": Ty::Var;
        }
    }
}

struct Files {
    field: String,
    plugin: String,
}

struct Strip {
    theme: Rc<Theme<Color>>,
    field: QmlElement,
    plugin: QmlElement,
    visits: usize,
}

impl View for Strip {
    const THEME: Option<Slot> = Some(strip::THEME);

    fn new(o: &Obj) -> Self {
        let files = o.engine().provided::<Files>().unwrap();
        Self {
            visits: 0,
            theme: theme_for(o, strip::THEME),
            field: Mount::<Self>::component(o, "name", &files.field, &[]).unwrap(),
            plugin: Mount::<Self>::component(o, "plugin", &files.plugin, &[]).unwrap(),
        }
    }

    fn changed(&mut self, o: &Obj, _: Slot) {
        self.theme = theme_for(o, strip::THEME);
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        let button = el()
            .size(24., 24.)
            .key("toggle")
            .hit()
            .role("button")
            .label("Switch")
            .focusable(true)
            .fill(self.theme.tokens);
        row().items_start().child(button).child(self.field.element().size(48., 24.)).child(self.plugin.element())
    }
}

#[test]
fn rust_layer_shares_shell_and_survives_reload_and_hotplug() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let shell = path.join("Main.qml");
    let plugin = path.join("Plugin.qml");
    fs::write(
        path.join("Store.qml"),
        r#"pragma Singleton
        import QtQuick
        QtObject {
            property color ink: "red"
            property string name: ""
        }
    "#,
    )
    .unwrap();
    fs::write(
        &shell,
        r#"import QtQuick
        Window {
            width: 60; height: 24; visible: true
            color: Store.ink
            title: Store.name
            function flip() { Store.ink = "blue" }
        }
    "#,
    )
    .unwrap();
    fs::write(
        path.join("Name.qml"),
        r#"import QtQuick
        TextInput {
            activeFocusOnTab: true
            onTextChanged: Store.name = text
        }
    "#,
    )
    .unwrap();
    let tile = r#"import QtQuick
        import Quickshell
        Rectangle {
            property alias saved: memory.count
            PersistentProperties { id: memory; reloadableId: "plugin"; property int count: 2 }
            function bump() { memory.count++ }
            implicitWidth: 24; implicitHeight: 24
            color: Store.ink
            Accessible.name: "Plugin"
            Accessible.role: Accessible.Button
            readonly property var panel: QsWindow.window
            property alias menu: popup
            property var kept
            function present(on) { kept ??= panel; kept.visible = on }
            function open() { popup.visible = true; return panel.itemRect(this).x }
            PopupWindow { id: popup; anchor.window: panel; implicitWidth: 30; implicitHeight: 20 }
        }
    "#;
    fs::write(&plugin, tile).unwrap();
    let off = Offscreen::default();
    let desktop = Desktop::with_renderer(off.text(), 1., GraphicsApi::Unknown);
    let platform = desktop.clone();
    let roots = Rc::new(RefCell::new(Vec::<WeakObj>::new()));
    let record = roots.clone();
    let store = url_of(&path.join("Store.qml"));
    let files = Rc::new(Files { field: url_of(&path.join("Name.qml")), plugin: url_of(&plugin) });
    let shape = |depth: f64| {
        let spec = LayerSpec {
            namespace: "strip".into(),
            anchors: 7,
            layer: 2,
            margins: Default::default(),
            exclusive_zone: depth as i32,
            keyboard: 2,
        };
        (spec, Size::new(0., depth))
    };
    let wanted = Rc::new(Cell::new(24.));
    let depth = wanted.clone();
    let app = App::new()
        .register(move |e| {
            e.provide(Rc::new(Host::new(platform.clone())));
            e.provide(Rc::new(dux_shell::ShellConfig { platform: Some(platform.clone()), ..Default::default() }));
            dux_shell::register(e);
            e.provide(files.clone());
            register_theme(e, |source, _| Theme {
                tokens: color(source.get_named("ink").unwrap().as_color().unwrap()),
                ..Default::default()
            });
        })
        .layer(move |e, _| {
            let files = e.provided::<Files>().unwrap();
            e.load(&files.plugin)?;
            let shared = singleton(e, &store).map_err(|e| vec![e])?;
            let root = Obj::new(e, e.native_type(&STRIP), None);
            root.set(strip::THEME, Value::Object(shared));
            root.set(item::item::ACTIVE_FOCUS_ON_TAB, true);
            record.borrow_mut().push(root.downgrade());
            let (spec, size) = shape(depth.get());
            Layer::new::<Strip>(root, spec, size).map(Some)
        });
    let load = |old: Option<&Layers>| -> Result<_, Vec<Error>> {
        let (engine, window) = services::open(&app, &shell)?;
        let layers = Layers::prepare(&app, &engine, old).inspect_err(|_| {
            window.destroy();
            engine.shut_down();
        })?;
        Ok((engine, window, layers))
    };
    let (engine, window, layers) = load(None).unwrap();
    dux_shell::reload(&window, None);
    layers.show();
    desktop.turn();
    let root = roots.borrow()[0].upgrade().unwrap();
    let scene = scene::of(&root).unwrap();
    let id = scene.client().window().unwrap().id();
    let handler = desktop.window(id).unwrap().handler.clone();
    let paint = |scene: &Scene| {
        handler.frame(Instant::now());
        off.render(&scene.draw(), 1.).unwrap()
    };
    let red = paint(&scene);
    assert_eq!(red.width, 800);
    for x in [8, 80] {
        assert_eq!(pixel(&red, x, 12), [255, 0, 0, 255]);
    }
    engine.invoke(&window, "flip", &[]).unwrap().unwrap();
    engine.poll();
    let blue = paint(&scene);
    for x in [8, 80] {
        assert_eq!(pixel(&blue, x, 12), [0, 0, 255, 255]);
    }
    assert!(handler.accessibility().unwrap().nodes.iter().any(|n| n.name == "Plugin"));
    focus::force(&root, focus::TAB);
    assert!(handler.input(tab(false)));
    assert!(handler.input(InputEvent::Ime(ImeEvent::Commit("abc".into()))));
    assert_eq!(&*window.get_named("title").unwrap().text(), "abc");
    assert!(handler.input(tab(true)));
    assert_eq!(scene.focus_item().as_ref(), Some(&root));
    let plugin_state = |o: &Obj| Mount::<Strip>::inspect(o, |s| (s.plugin.object().clone(), s.visits)).unwrap();
    let popup_opens = |tile: &Obj| {
        let panel = tile.get_named("panel").unwrap().as_object().expect("QML in a layer has a QsWindow");
        assert_eq!(panel.get_named("width").unwrap().number(), 800.);
        assert!(panel.get_named("backingWindowVisible").unwrap().truthy());
        assert_eq!(tile.engine().invoke(tile, "open", &[]).unwrap().unwrap().number(), 72.);
        let menu = tile.get_named("menu").unwrap().as_object().unwrap();
        desktop.turn();
        let popup = scene::of(&menu.get_named("contentItem").unwrap().as_object().unwrap()).unwrap();
        popup.client().window().unwrap().id()
    };
    let popup = popup_opens(&plugin_state(&root).0);
    let seated = plugin_state(&root).0;
    let panel = seated.get_named("panel").unwrap().as_object().unwrap();
    for on in [false, true] {
        engine.invoke(&seated, "present", &[Value::Bool(on)]).unwrap().unwrap();
        desktop.turn();
        assert_eq!(panel.get_named("backingWindowVisible").unwrap().truthy(), on);
        assert_eq!(scene::of(&root).is_some(), on);
    }
    let (spec, size) = shape(40.);
    assert!(Layer::reshape(&root, spec, size));
    desktop.turn();
    assert_eq!((root.num(item::item::WIDTH), root.num(item::item::HEIGHT)), (800., 40.));
    wanted.set(40.);
    fs::write(&plugin, "import QtQuick\nRectangle { bogus: 2 }").unwrap();
    let errors = load(Some(&layers)).err().unwrap();
    assert_eq!(errors[0].url.as_deref(), Some(url_of(&plugin).as_str()));
    assert!(handler.input(tab(false)));
    assert!(handler.input(InputEvent::Ime(ImeEvent::Commit("d".into()))));
    assert_eq!(&*window.get_named("title").unwrap().text(), "abcd");
    engine.invoke(&plugin_state(&root).0, "bump", &[]).unwrap().unwrap();
    assert!(Mount::<Strip>::update(&root, |s, _| s.visits += 1));
    assert_eq!(plugin_state(&root).1, 1);
    fs::write(&plugin, tile.replace("Store.ink", "\"white\"")).unwrap();
    let (next, new_window, mut next_layers) = load(Some(&layers)).unwrap();
    dux_shell::reload_with_roots(&new_window, Some(&window), next_layers.roots(Some(&layers)));
    drop(layers);
    window.destroy();
    engine.shut_down();
    assert!(root.is_destroyed());
    assert!(desktop.window(popup).is_none());
    next_layers.show();
    dux_shell::post_reload(&next);
    let next_root = roots.borrow()[1].upgrade().unwrap();
    assert_eq!(scene::of(&next_root).unwrap().client().window().unwrap().id(), id);
    let popup = popup_opens(&plugin_state(&next_root).0);
    let (plugin, visits) = plugin_state(&next_root);
    assert_eq!(plugin.get_named("saved").unwrap().number(), 3.);
    assert_eq!(visits, 0);
    assert!(scene::of(&next_root).unwrap().ime().is_none());
    assert_eq!(pixel(&paint(&scene::of(&next_root).unwrap()), 80, 12), [255; 4]);
    let mut screens = desktop.screens();
    let mut second = screens[0].clone();
    second.id = 2;
    screens.push(second);
    next_layers.sync(&app, &next, &*desktop, &screens);
    let extra = roots.borrow()[2].upgrade().unwrap();
    let second_id = scene::of(&extra).unwrap().client().window().unwrap().id();
    next_layers.sync(&app, &next, &*desktop, &screens[1..]);
    assert!(next_root.is_destroyed());
    assert!(desktop.window(id).is_none());
    assert!(desktop.window(popup).is_none());
    handler.event(WindowEvent::ActiveChanged(true));
    assert!(!handler.input(tab(false)));
    assert!(desktop.window(second_id).is_some());
    assert!(!extra.is_destroyed());
    drop(next_layers);
    assert!(desktop.window(second_id).is_none());
    new_window.destroy();
    next.shut_down();
}
