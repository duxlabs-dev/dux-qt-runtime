use super::*;
use rune::Mods;

macro_rules! keypad {
    ($name:ident $(, $kind:ident)?) => {
        #[derive(QmlView)]
        #[qml(signal fn heard(what: String, x: f64) $(, $kind)?)]
        struct $name {
            label: String,
            #[qml(events)]
            events: Events,
        }

        impl $name {
            fn render(&self, _: &mut Cx<Self>) -> El {
                let both = el().key("both").focusable(true).size(20., 20.).on_press(|s: &mut Self| s.heard("left".into(), 0.));
                let both = both
                    .on_press_with(Mods::SHIFT, |s: &mut Self| s.heard("shift".into(), 0.))
                    .on_secondary_press(|s: &mut Self, p, _| s.heard("right".into(), p.x.into()))
                    .on_middle_press(|s: &mut Self, tx: &mut rune::Tx| s.heard("middle".into(), if tx.mods().shift { 1. } else { 0. }));
                let left = el().key("left").focusable(true).size(20., 20.).on_press(|s: &mut Self| s.heard("left".into(), 0.));
                row().items_start().child(both).child(left)
            }
        }
    };
}

keypad!(Keypad);
keypad!(StillKeypad, snapshot_button);

pub(super) fn register(engine: &Engine) {
    Keypad::register(engine, "Test.Native");
    StillKeypad::register(engine, "Test.Native");
}

struct Stage {
    engine: Engine,
    scene: Scene,
    root: Obj,
    time: std::cell::Cell<u64>,
}

impl Stage {
    fn new(kind: &str) -> Self {
        let qml = r#"
            import QtQuick
            import Test.Native
            Item {
                id: page
                width: 60; height: 32
                property string log: ""
                MouseArea {
                    anchors.fill: parent
                    acceptedButtons: Qt.AllButtons
                    onPressed: e => page.log += "below" + e.button + " "
                }
                Keypad {
                    x: 4; width: 40; height: 20; activeFocusOnTab: true
                    onHeard: (what, x) => page.log += what + (x ? x : "") + " "
                }
            }
        "#;
        let (engine, scene, root) =
            scene(&Offscreen::default(), Box::leak(qml.replace("Keypad", kind).into_boxed_str()));
        scene.set_active(true);
        scene.frame(Instant::now()).unwrap();
        Self { engine, scene, root, time: std::cell::Cell::new(0) }
    }

    fn event(&self, button: Button, x: f64, modifiers: Modifiers, is_press: bool) {
        let (pos, time_ms) = (Point::new(x, 10.), self.time.get() + 1000);
        self.time.set(time_ms);
        self.scene.input(&match is_press {
            true => InputEvent::PointerPress { pos, button, modifiers, time_ms },
            false => InputEvent::PointerRelease { pos, button, modifiers, time_ms },
        });
        self.scene.frame(Instant::now());
    }

    fn click(&self, button: Button, x: f64, modifiers: Modifiers) {
        self.event(button, x, modifiers, true);
        self.event(button, x, modifiers, false);
    }

    fn log(&self) -> String {
        let log = self.root.get_named("log").unwrap().text().to_string();
        self.root.set(self.root.ty().slot(dux_engine::Atom::new("log")).unwrap(), Value::str(""));
        log.trim_end().to_owned()
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.root.destroy();
        self.engine.shut_down();
    }
}

#[test]
fn other_buttons_go_to_the_view_that_takes_them_and_else_below() {
    for kind in ["Keypad", "StillKeypad"] {
        let stage = Stage::new(kind);
        for (button, taken, passed) in
            [(Button::LEFT, "left", "left"), (Button::RIGHT, "right11", "below2"), (Button::MIDDLE, "middle", "below4")]
        {
            stage.click(button, 15., Modifiers::NONE);
            assert_eq!(stage.log(), taken, "{kind}");
            stage.click(button, 35., Modifiers::NONE);
            assert_eq!(stage.log(), passed, "{kind}");
        }
        stage.click(Button::BACK, 15., Modifiers::NONE);
        assert_eq!(stage.log(), "below8", "{kind}");
        stage.click(Button::LEFT, 15., Modifiers::SHIFT);
        stage.click(Button::LEFT, 15., Modifiers::NONE);
        assert_eq!(stage.log(), "shift left", "{kind}");
        stage.click(Button::MIDDLE, 15., Modifiers::SHIFT);
        assert_eq!(stage.log(), "middle1", "{kind}");
    }
}

#[test]
fn a_button_released_over_a_held_one_leaves_that_held() {
    for kind in ["Keypad", "StillKeypad"] {
        let stage = Stage::new(kind);
        stage.event(Button::LEFT, 35., Modifiers::NONE, true);
        stage.click(Button::RIGHT, 35., Modifiers::NONE);
        stage.event(Button::LEFT, 35., Modifiers::NONE, false);
        assert_eq!(stage.log(), "left", "{kind}");
    }
}

#[test]
fn the_menu_key_opens_what_a_right_click_does() {
    let stage = Stage::new("Keypad");
    assert!(stage.scene.input(&tab(false)));
    for (key, modifiers) in [(0x0100_0055, Modifiers::NONE), (0x0100_0039, Modifiers::SHIFT)] {
        assert!(stage.scene.input(&key_press(key, modifiers)));
        stage.scene.frame(Instant::now());
        assert!(stage.log().starts_with("right"));
    }
    assert!(stage.scene.input(&tab(false)));
    assert!(!stage.scene.input(&key_press(0x0100_0055, Modifiers::NONE)));
}
