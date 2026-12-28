use super::*;

class! {
    pub(super) FORM "Form": ITEM, mod form {
        state: |_| Mount::<Form>::create();
    }
}

struct Form {
    right: QmlElement,
    left: QmlElement,
    edits: [rune::edit::TextEdit; 2],
}

impl View for Form {
    fn new(o: &Obj) -> Self {
        let field = |key| Mount::<Self>::component(o, key, "qrc:/Note.qml", &[("text", Value::str(key))]).unwrap();
        Self { right: field("right"), left: field("left"), edits: ["one", "two"].map(rune::edit::TextEdit::new) }
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        let edit = |i: usize| {
            rune::text_input(&self.edits[i], rune::TextStyle::new(12., 400.))
                .key(format!("field{i}"))
                .label(format!("Field {i}"))
                .single_line()
                .size(30., 22.)
                .on_edit(move |s: &mut Self| &mut s.edits[i])
        };
        row()
            .items_start()
            .child(edit(0))
            .child(self.left.element().size(28., 30.))
            .child(self.right.element().size(28., 30.))
            .child(edit(1))
    }
}

#[test]
fn interleaved() {
    let (_engine, scene, root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 160; height: 32
            TextInput { activeFocusOnTab: true; text: "start" }
            Form { width: 120; height: 30; activeFocusOnTab: true }
            TextInput { activeFocusOnTab: true; text: "end" }
        }
    "#,
    );
    scene.set_size(Size::new(160., 32.));
    scene.set_active(true);
    scene.frame(Instant::now());
    let children = item::children(&root);
    focus::force(&children[0], focus::OTHER);
    let walk = |back, names: &[&str]| {
        for name in names {
            assert!(scene.input(&tab(back)));
            assert_eq!(scene.ime().map(|s| s.text), Some(name.to_string()), "{name} on {:?}", scene.focus_item());
        }
    };
    walk(false, &["one", "left", "right", "two", "end"]);
    walk(true, &["two", "right", "left", "one", "start"]);
    let mount = Mount::<Form>::of(&children[1]);
    let (left, right) = {
        let tree = mount.tree.borrow();
        let form = tree.as_ref().unwrap().state();
        (form.left.object().clone(), form.right.object().clone())
    };
    left.set(item::item::ENABLED, false);
    right.set(item::item::VISIBLE, false);
    walk(false, &["one", "two", "end"]);
    walk(true, &["two", "one", "start"]);
}
