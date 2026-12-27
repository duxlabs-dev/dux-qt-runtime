use super::*;
use dux_quick::{access, item::item::VISIBLE};
use std::time::SystemTime;

thread_local!(static VIEWS: Cell<usize> = const { Cell::new(0) });

macro_rules! fact {
    ($name:ident, $kind:ident) => {
        #[derive(QmlView)]
        #[qml($kind)]
        pub(super) struct $name {
            label: String,
            tint: super::super::Color,
            is_broken: bool,
            is_timed: bool,
        }

        impl $name {
            fn render(&self, cx: &mut Cx<Self>) -> El {
                VIEWS.set(VIEWS.get() + 1);
                assert!(!self.is_broken, "bad reading");
                if self.is_timed {
                    cx.wake_at_wall_time(SystemTime::now() + Duration::from_secs(60));
                }
                let label = rune::text(self.label.clone()).font(rune::TextStyle::new(11., 400.)).color(Color::WHITE);
                row().items_center().px(4.).py(3.).radius(5.).fill(color(self.tint)).child(label)
            }
        }
    };
}

fact!(Fact, snapshot);
fact!(LiveFact, instant);

pub(super) fn register(engine: &Engine) {
    Fact::register(engine, "Test.Native");
    LiveFact::register(engine, "Test.Native");
}

fn of_kind(kind: &str, qml: &str) -> &'static str {
    let qml =
        format!("import QtQuick\nimport Test.Native\nRectangle {{ width: 120; height: 100; color: 'black'\n{qml}\n}}");
    Box::leak(qml.replace("Fact", kind).into_boxed_str())
}

fn holds_tree(o: &Obj) -> bool {
    o.state::<Mount<Fact>>().is_some_and(|m| m.tree.borrow().is_some())
}

#[test]
fn snapshots_drawn_together_look_as_each_on_its_own_tree() {
    let off = Offscreen::default();
    let qml = r#"
        Fact { label: "One"; tint: "red" }
        Fact { x: 3; y: 24.2; label: "Another"; tint: "teal"; width: 90 }
        Fact { x: 60; y: 0; width: 50; height: 22; label: "Longer than that"; clip: true }
        Fact { x: 2; y: 50; label: ""; tint: "blue"; height: 30 }
        Text { objectName: "size"; property Item of: parent.children[0]; y: 80; color: "white"
            text: of.implicitWidth + "x" + of.implicitHeight }
    "#;
    for scale in [1., 1.25, 1.5, 1.3] {
        let draw = |kind| {
            let (engine, scene, root) = scene(&off, of_kind(kind, qml));
            scene.set_size(Size::new(120., 100.));
            scene.set_scale(scale);
            let frame = scene.frame(Instant::now()).unwrap();
            let pixels = off.render(&frame, scale).unwrap();
            assert!(!item::children(&root).iter().any(holds_tree));
            engine.shut_down();
            pixels
        };
        let (together, alone) = (draw("Fact"), draw("LiveFact"));
        assert!(together.rgba == alone.rgba, "scale {scale}");
    }
}

#[test]
fn a_snapshot_draws_again_only_where_a_property_changed() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        of_kind("Fact", "Repeater { model: 4; Fact { y: index * 20; width: 40; height: 18; label: index } }"),
    );
    scene.set_size(Size::new(120., 100.));
    scene.frame(Instant::now()).unwrap();
    let facts: Vec<_> = item::children(&root).into_iter().filter(|o| o.state::<Mount<Fact>>().is_some()).collect();
    assert_eq!(facts.len(), 4);
    VIEWS.set(0);
    facts[2].set(__fact_slots::PROP_LABEL, Value::str("9"));
    scene.frame(Instant::now()).unwrap();
    assert_eq!(VIEWS.get(), 1);
    facts[1].set(VISIBLE, false);
    facts[1].set(__fact_slots::PROP_LABEL, Value::str("8"));
    scene.frame(Instant::now()).unwrap();
    assert_eq!(VIEWS.get(), 1);
    facts[1].set(VISIBLE, true);
    scene.frame(Instant::now()).unwrap();
    assert_eq!(VIEWS.get(), 2);
    engine.shut_down();
}

#[test]
fn a_snapshot_that_panics_hides_only_itself() {
    let off = Offscreen::default();
    let qml = r#"
        Fact { width: 30; height: 20; tint: "red" }
        Fact { x: 30; width: 30; height: 20; tint: "red"; isBroken: true }
        Fact { x: 60; width: 30; height: 20; tint: "red" }
    "#;
    let (engine, scene, _root) = scene(&off, of_kind("Fact", qml));
    let warnings = Rc::new(Cell::new(0));
    let seen = warnings.clone();
    engine.on_warning(move |_| seen.set(seen.get() + 1));
    scene.set_size(Size::new(120., 100.));
    let pixels = off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    let red = [15, 45, 75].map(|x| pixel(&pixels, x, 3)[0]);
    assert_eq!(red, [255, 0, 255]);
    assert_eq!(warnings.get(), 1);
    engine.shut_down();
}

#[test]
fn a_snapshot_with_a_clock_keeps_its_own_tree() {
    let off = Offscreen::default();
    let qml = r#"
        Fact { width: 30; height: 20; tint: "red" }
        Fact { x: 30; width: 30; height: 20; tint: "red"; isTimed: true }
    "#;
    let (engine, scene, root) = scene(&off, of_kind("Fact", qml));
    scene.set_size(Size::new(120., 100.));
    let pixels = off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    assert_eq!([15, 45].map(|x| pixel(&pixels, x, 3)[0]), [255, 255]);
    let facts = item::children(&root);
    assert_eq!([holds_tree(&facts[0]), holds_tree(&facts[1])], [false, true]);
    engine.shut_down();
}

#[test]
fn a_reader_hears_each_snapshot() {
    let (engine, scene, _root) =
        scene(&Offscreen::default(), of_kind("Fact", r#"Fact { label: "Paris" } Fact { y: 40; label: "Oslo" }"#));
    scene.set_size(Size::new(120., 100.));
    scene.frame(Instant::now());
    let tree = access::ask(&scene);
    let at = |name: &str| tree.nodes.iter().find(|n| n.name == name || n.value == name).map(|n| n.rect.y);
    let (first, second) = (at("Paris").unwrap(), at("Oslo").unwrap());
    assert!(first < 20. && (40.0..60.).contains(&second), "{first} {second}");
    engine.shut_down();
}

#[test]
fn rows_that_scroll_are_neither_built_nor_drawn_again() {
    let off = Offscreen::default();
    let qml = r#"
        Item { width: 120; height: 100; clip: true
            Item { width: 120; height: 100
                Repeater { model: 5; Fact { y: index * 20 - 10; label: "Row " + index; width: 100; height: 18 } } } }
    "#;
    let (engine, scene, root) = scene(&off, of_kind("Fact", qml));
    scene.set_size(Size::new(120., 100.));
    let content = &item::children(&item::children(&root)[0])[0];
    let shown = || off.measure(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    shown();
    VIEWS.set(0);
    let mut last = 0;
    for y in 1..5 {
        content.set(item::item::Y, Value::Number(f64::from(y)));
        last = shown().kept;
    }
    assert_eq!(VIEWS.get(), 0);
    assert!(last > 20, "{last}");
    engine.shut_down();
}
