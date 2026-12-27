use super::*;
use dux_quick::{
    access,
    drag::{self, area, event},
};
use dux_scene::{AccessAction, Rect};

class! {
    DESK "Desk": ITEM, mod desk {
        state: |_| Mount::<Desk>::create();
    }
}

pub(super) fn register(e: &Engine) {
    e.register("Test.Native", &[], &[("Desk", &DESK)]);
    e.register_embedded(
        "Test.Native",
        "Note",
        "qrc:/Note.qml",
        r#"
        import QtQuick
        TextInput {
            id: note
            activeFocusOnTab: true
            Accessible.name: "Plugin"
            Drag.keys: ["note"]
            DropArea {
                anchors.fill: parent
                keys: ["desk"]
                onDropped: drop => {
                    note.text = drop.source.objectName
                    drop.acceptProposedAction()
                }
            }
            MouseArea {
                y: 18; width: 28; height: 12
                onPressed: mouse => {
                    note.Drag.hotSpot = Qt.point(mouse.x, y + mouse.y)
                    note.Drag.active = true
                }
                onPositionChanged: mouse => note.Drag.hotSpot = Qt.point(mouse.x, y + mouse.y)
                onReleased: note.Drag.drop()
                onCanceled: note.Drag.cancel()
            }
        }
    "#,
    );
}

struct Desk {
    plugin: QmlElement,
    edit: rune::edit::TextEdit,
    events: Events,
}

impl View for Desk {
    fn new(o: &Obj) -> Self {
        let plugin = Mount::<Self>::component(o, "plugin", "qrc:/Note.qml", &[]).unwrap();
        let receiver = Obj::of(o.engine(), &drag::DROP_AREA);
        receiver.set_parent(Some(o));
        item::set_parent_item(&receiver, Some(o));
        item::set_geometry(&receiver, Rect::new(0., 0., 28., 30.));
        receiver.set(area::KEYS, Value::from(vec![Value::str("note")]));
        receiver.on(area::DROPPED, |area, args| {
            let drop = args[0].as_object().unwrap();
            let source = drop.obj(event::SOURCE).unwrap();
            let text = source.get_named("text").unwrap().text();
            let accepted = Mount::<Self>::update(&area.parent().unwrap(), |s, tx| {
                s.edit = rune::edit::TextEdit::new(text.to_string());
                tx.instant();
            });
            drop.set(event::ACCEPTED, accepted);
        });
        Self { plugin, edit: rune::edit::TextEdit::new(""), events: Events::default() }
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        let edit = rune::text_input(&self.edit, rune::TextStyle::new(12., 400.))
            .key("editor")
            .label("Desk")
            .single_line()
            .size(28., 18.)
            .on_edit(|s: &mut Self| &mut s.edit);
        let handle = el().size(28., 12.).key("handle").hit().on_drag(|s: &mut Self, drag, _| s.events.drag(drag));
        row().items_start().child(rune::col().child(edit).child(handle)).child(self.plugin.element().size(28., 30.))
    }

    fn events(&mut self) -> Events {
        std::mem::take(&mut self.events)
    }
}

#[test]
fn editor_plugin() {
    let (engine, scene, root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 60; height: 32
            Item { activeFocusOnTab: true }
            Desk {
                x: 2; y: 1; width: 56; height: 30
                objectName: "desk"
                activeFocusOnTab: true
                Drag.keys: ["desk"]
            }
            Item { activeFocusOnTab: true }
        }
    "#,
    );
    scene.set_active(true);
    scene.set_scale(1.5);
    scene.frame(Instant::now());
    let children = item::children(&root);
    let desk = &children[1];
    let mount = Mount::<Desk>::of(desk);
    let plugin = mount.tree.borrow().as_ref().unwrap().state().plugin.object().clone();
    let compose = |text: &str| {
        let send = |e| assert!(scene.input(&InputEvent::Ime(e)));
        send(ImeEvent::Preedit { text: "ka".into(), caret: Some(2) });
        assert!(scene.ime().unwrap().composing);
        send(ImeEvent::Commit(text.into()));
        assert_eq!(scene.ime().unwrap().text, text);
    };
    focus::force(&children[0], focus::OTHER);
    assert!(scene.input(&tab(false)));
    assert_eq!(scene.focus_item().as_ref(), Some(desk));
    compose("か");
    assert!(scene.input(&tab(false)));
    assert_eq!(scene.focus_item().as_ref(), Some(&plugin));
    compose("カ");
    assert!(scene.input(&tab(true)));
    assert_eq!(scene.ime().unwrap().text, "か");
    scene.frame(Instant::now());
    let tree = access::ask(&scene);
    let native = tree.focus.unwrap();
    let qml = tree.nodes.iter().find(|n| n.name == "Plugin").unwrap().id;
    assert_ne!(native, qml);
    for id in [qml, native] {
        access::act(&scene, id, &AccessAction::Focus);
        scene.frame(Instant::now());
        assert_eq!(access::ask(&scene).focus, Some(id));
    }
    let drag = |x, to, time_ms, cancel| {
        let modifiers = Modifiers::NONE;
        let button = Button::LEFT;
        let pos = Point::new(x, 24.);
        assert!(scene.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms }));
        let pos = Point::new(to, 24.);
        scene.input(&InputEvent::PointerMove { pos, modifiers, time_ms: time_ms + 30 });
        engine.poll();
        if cancel {
            desk.set(item::item::VISIBLE, false);
            assert!(!desk.attached(&drag::DRAG).flag(drag::drag::ACTIVE));
            desk.set(item::item::VISIBLE, true);
        }
        scene.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms: time_ms + 60 });
        scene.frame(Instant::now());
    };
    drag(42., 12., 10, false);
    assert_eq!(mount.tree.borrow().as_ref().unwrap().state().edit.text, "カ");
    drag(12., 42., 200, true);
    assert_eq!(&*plugin.get_named("text").unwrap().text(), "カ");
    drag(12., 42., 500, false);
    assert_eq!(&*plugin.get_named("text").unwrap().text(), "desk");
    root.destroy();
    engine.shut_down();
}

#[test]
fn toplevel_with_plugin_survives_output_changes() {
    use dux_scene::WindowEvent;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Main.qml");
    std::fs::write(&file, "import QtQuick\nQtObject {}").unwrap();
    let off = Offscreen::default();
    let desktop = Desktop::with_renderer(off.text(), 1., GraphicsApi::Unknown);
    let platform = desktop.clone();
    let app = crate::App::new()
        .register(move |engine| {
            engine.provide(Rc::new(Host::new(platform.clone())));
            register(engine);
        })
        .toplevel::<Desk>("desk", "Desk", Size::new(56., 30.), |engine| {
            let root = Obj::of(engine, &DESK);
            root.set(ACTIVE_FOCUS_ON_TAB, true);
            Ok(root)
        });
    let (engine, shell) = services::open(&app, &file).unwrap();
    let mut windows = Layers::prepare(&app, &engine, None).unwrap();
    windows.show();
    desktop.turn();
    let root = windows.roots(None).next().unwrap().0.clone();
    let scene = scene::of(&root).unwrap();
    let id = scene.client().window().unwrap().id();
    let handler = desktop.window(id).unwrap().handler.clone();
    item::update(&root);
    let frame = handler.frame(Instant::now()).unwrap();
    assert_eq!(frame.size, Size::new(56., 30.));
    assert_eq!(off.render(&frame, 1.).unwrap().width, 56);
    windows.sync(&app, &engine, &*desktop, &[]);
    handler.event(WindowEvent::Resized(Size::new(80., 40.)));
    assert_eq!(root.num(item::item::WIDTH), 80.);
    focus::force(&root, focus::TAB);
    assert!(handler.input(tab(false)));
    assert!(handler.input(InputEvent::Ime(ImeEvent::Commit("abc".into()))));
    assert_eq!(scene.ime().unwrap().text, "abc");
    assert!(handler.input(tab(true)));
    assert_eq!(scene.focus_item().as_ref(), Some(&root));
    handler.event(WindowEvent::CloseRequested);
    assert!(desktop.window(id).is_none());
    assert!(root.is_destroyed());
    assert!(handler.frame(Instant::now()).is_none());
    drop(windows);
    shell.destroy();
    engine.shut_down();
}
