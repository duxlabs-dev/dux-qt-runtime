use super::*;

macro_rules! hinted {
    ($name:ident, $kind:ident) => {
        #[derive(QmlView)]
        #[qml($kind, help)]
        struct $name {
            label: String,
        }

        impl $name {
            fn render(&self, _: &mut Cx<Self>) -> El {
                let hint = |fill| el().size(10., 10.).fill(fill).help(self.label.clone()).help_delay(0.);
                row()
                    .items_start()
                    .child(hint(Color::WHITE))
                    .child(hint(color(super::super::Color::from_u8(255, 0, 0, 255))))
            }
        }
    };
}

hinted!(Hinted, instant);
hinted!(HintedButton, snapshot_button);

#[derive(QmlView)]
#[qml(snapshot)]
struct Pair {
    is_far: bool,
}

impl Pair {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let first = el().size(10., 10.).fill(Color::WHITE).ml(if self.is_far { 4. } else { 0. });
        row().w_full().items_start().child(first)
    }
}

#[derive(QmlView)]
struct LivePair {}

impl LivePair {
    fn render(&self, _: &mut Cx<Self>) -> El {
        row().w_full().items_start().child(el().size(10., 10.).fill(Color::WHITE))
    }
}

pub(super) fn register(engine: &Engine) {
    Hinted::register(engine, "Test.Native");
    HintedButton::register(engine, "Test.Native");
    Pair::register(engine, "Test.Native");
    LivePair::register(engine, "Test.Native");
}

#[test]
fn a_tooltip_is_handed_to_qml() {
    for kind in ["Hinted", "HintedButton"] {
        let off = Offscreen::default();
        let qml = r#"
            import QtQuick
            import Test.Native
            Item {
                width: 60; height: 32
                property string tip: ""
                property alias piece: piece
                property alias below: below
                MouseArea { id: below; anchors.fill: parent; hoverEnabled: true }
                Hinted {
                    id: piece; x: 4; width: 20; height: 10; label: "Close"
                    onHelped: (text, x, y, width, height) => parent.tip = [text, x, y, width, height].join(" ")
                }
            }
        "#;
        let (engine, scene, root) = scene(&off, Box::leak(qml.replace("Hinted", kind).into_boxed_str()));
        let now = Instant::now();
        let run = |n: u64| scene.frame(now + Duration::from_millis(n * 16));
        let draw = |frame| off.render(&frame, 1.).unwrap().rgba.to_vec();
        let tip = || root.get_named("tip").unwrap().text().to_string();
        let point = |x| {
            scene.input(&InputEvent::PointerMove { pos: Point::new(x, 5.), modifiers: Modifiers::NONE, time_ms: 1 });
        };
        let before = draw(run(0).unwrap());
        point(18.);
        let is_same = |n| run(n).is_none_or(|frame| draw(frame) == before);
        assert!((1..40).all(is_same), "{kind}");
        assert_eq!(tip(), "Close 10 0 10 10", "{kind}");
        let below = root.get_named("below").unwrap().as_object().unwrap();
        assert_eq!(below.get_named("containsMouse").unwrap().truthy(), kind == "Hinted");
        point(50.);
        (40..60).for_each(|n| drop(run(n)));
        assert_eq!(tip(), " 0 0 0 0", "{kind}");
        point(8.);
        (60..80).for_each(|n| drop(run(n)));
        assert_eq!(tip(), "Close 0 0 10 10", "{kind}");
        let piece = root.get_named("piece").unwrap().as_object().unwrap();
        piece.set(item::item::VISIBLE, false);
        assert_eq!(tip(), " 0 0 0 0", "{kind}");
        root.destroy();
        engine.shut_down();
    }
}

#[test]
fn a_view_follows_layout_mirroring() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 60; height: 32; color: "black"
            property bool mirrored: false
            property bool far: false
            LayoutMirroring.enabled: mirrored
            LayoutMirroring.childrenInherit: true
            Pair { width: 60; height: 10; isFar: parent.far }
            LivePair { y: 16; width: 60; height: 10 }
        }
    "#,
    );
    let set = |name, value: bool| root.set(root.ty().slot(dux_engine::Atom::new(name)).unwrap(), value);
    let lit = || {
        let pixels = off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
        [2, 12, 47, 57].map(|x| [5, 21].map(|y| pixel(&pixels, x, y)[0] == 255))
    };
    let (none, both) = ([false; 2], [true; 2]);
    assert_eq!(lit(), [both, none, none, none]);
    set("mirrored", true);
    assert_eq!(lit(), [none, none, none, both]);
    set("far", true);
    assert_eq!(lit(), [none, none, [true, false], [false, true]]);
    set("mirrored", false);
    assert_eq!(lit(), [[false, true], [true, false], none, none]);
    root.destroy();
    engine.shut_down();
}
