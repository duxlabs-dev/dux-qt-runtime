use super::*;

#[derive(QmlView)]
#[qml(method fn reset())]
pub(super) struct BrokenDial {
    broken: bool,
}

impl BrokenDial {
    fn render(&self, _: &mut Cx<Self>) -> El {
        assert!(!self.broken, "bad reading");
        el().key("dial").size(14., 18.).fill(Color::WHITE).hit().on_press(|_: &mut Self| panic!("bad press"))
    }

    fn reset(_: &Obj) {
        panic!("bad reset")
    }
}

#[test]
fn failed_views_leave_siblings_running() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 60; height: 32; color: "red"
            property bool changed: false
            BrokenDial { width: 14; height: 18; broken: true }
            BrokenDial { x: 14; width: 14; height: 18 }
            BrokenDial { x: 28; width: 14; height: 18 }
            Rectangle {
                x: 42; width: 18; height: 18
                color: parent.changed ? "blue" : "white"
                MouseArea { anchors.fill: parent; onClicked: parent.parent.changed = true }
            }
            Label { y: 18; width: 24; height: 14 }
        }
    "#,
    );
    let warnings = Rc::new(RefCell::new(Vec::new()));
    let log = warnings.clone();
    engine.on_warning(move |e| log.borrow_mut().push(e.to_string()));
    scene.set_active(true);
    scene.frame(Instant::now());
    let children = item::children(&root);
    for (time_ms, x) in [(1, 21.), (201, 49.)] {
        click(&scene, Point::new(x, 9.), time_ms);
    }
    for _ in 0..2 {
        engine.invoke(&children[2], "reset", &[]).unwrap().unwrap();
    }
    let frame = scene.frame(Instant::now()).unwrap();
    let pixels = off.render(&frame, 1.).unwrap();
    for x in [7, 21, 35] {
        assert_eq!(pixel(&pixels, x, 9), [255, 0, 0, 255]);
    }
    assert_eq!(pixel(&pixels, 49, 9), [0, 0, 255, 255]);
    assert!(scene.frame(Instant::now()).is_none());
    let warnings = warnings.borrow();
    assert_eq!(warnings.len(), 3, "{warnings:?}");
    for (message, why) in warnings.iter().zip(["bad reading", "bad press", "bad reset"]) {
        assert!(message.contains("BrokenDial") && message.contains(why), "{message}");
    }
    root.destroy();
    engine.shut_down();
}
