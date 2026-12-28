use dux_scene::DropEvent;

use super::*;

#[derive(QmlView)]
#[qml(instant)]
struct Basket {
    #[qml(local)]
    got: Vec<String>,
    #[qml(local)]
    is_over: bool,
    #[qml(local)]
    edit: rune::edit::TextEdit,
}

impl Basket {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let texts = el()
            .size(20., 10.)
            .on_drop_text(|s: &mut Self, text, _| s.got.push(text.into()))
            .on_drop_hover(|s: &mut Self, is_over, _| s.is_over = is_over);
        let files = el().size(20., 10.).accepts_extensions(&["png"]).on_drop_files(|s: &mut Self, paths, _| {
            s.got.extend(paths.iter().map(|path| path.display().to_string()));
        });
        let style = rune::TextStyle::new(8., 400.);
        let field = rune::text_input(&self.edit, style)
            .key("text")
            .label("Text")
            .single_line()
            .size(20., 10.)
            .on_edit(|s: &mut Self| &mut s.edit);
        rune::col().items_start().child(texts).child(files).child(field)
    }
}

pub(super) fn register(engine: &Engine) {
    Basket::register(engine, "Test.Native");
}

const STAGE: &str = r#"
    import QtQuick
    import Test.Native
    Item {
        width: 60; height: 32
        property alias card: card
        property alias basket: basket
        property int behind: 0
        DropArea { anchors.fill: parent; onEntered: parent.behind++ }
        Basket { id: basket; width: 20; height: 30 }
        Item {
            id: card
            x: 40; width: 8; height: 8
            Drag.mimeData: ({ "text/plain": "from QML" })
            function drop() { return Drag.drop() }
        }
    }
"#;

fn state<T>(basket: &Obj, read: impl FnOnce(&Basket) -> T) -> T {
    Mount::<Basket>::inspect(basket, read).unwrap()
}

#[test]
fn a_native_element_takes_what_a_qml_item_drops() {
    let (engine, scene, root) = scene(&Offscreen::default(), STAGE);
    let (card, basket) = (item_named(&root, "card"), item_named(&root, "basket"));
    let step = || {
        engine.poll();
        scene.frame(Instant::now());
    };
    step();
    let drag = card.attached(&dux_quick::drag::DRAG);
    drag.set(dux_quick::drag::drag::ACTIVE, true);
    card.set(item::item::X, 4.);
    step();
    step();
    assert!(state(&basket, |s| s.is_over));
    card.set(item::item::X, 40.);
    step();
    step();
    assert!(!state(&basket, |s| s.is_over));
    assert_eq!(root.get_named("behind").unwrap().number(), 2.);
    card.set(item::item::X, 4.);
    step();
    assert_eq!(engine.invoke(&card, "drop", &[]).unwrap().unwrap().number(), 1.);
    step();
    assert_eq!(state(&basket, |s| s.got.clone()), ["from QML"]);
    assert!(!state(&basket, |s| s.is_over));
    root.destroy();
    engine.shut_down();
}

#[test]
fn native_elements_and_fields_take_drops_from_other_apps() {
    let (engine, scene, root) = scene(&Offscreen::default(), STAGE);
    let basket = root.get_named("basket").unwrap().as_object().unwrap().clone();
    let send = |event| scene.input(&InputEvent::Drop(event));
    let bring = |y, format: &str, data: &str| {
        let pos = Point::new(5., y);
        let is_taken = send(DropEvent::Enter { pos, formats: vec![format.into()], actions: 1 });
        let data = vec![(format.into(), data.as_bytes().to_vec())];
        send(DropEvent::Drop { pos, data, action: 1 });
        scene.frame(Instant::now());
        is_taken
    };
    scene.frame(Instant::now());
    assert!(bring(15., "text/uri-list", "file:///a%20b.png\r\n"));
    assert!(bring(5., "text/plain", "words"));
    assert!(bring(25., "text/plain;charset=utf-8", "typed"));
    assert_eq!(state(&basket, |s| s.got.clone()), ["/a b.png", "words"]);
    assert_eq!(state(&basket, |s| s.edit.text.to_string()), "typed");
    root.destroy();
    engine.shut_down();
}
