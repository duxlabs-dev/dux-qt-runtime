use super::*;

struct Roll<'a> {
    scene: &'a Scene,
    now: Instant,
    time: u64,
}

impl<'a> Roll<'a> {
    fn new(scene: &'a Scene) -> Self {
        let now = Instant::now();
        scene.frame(now);
        Self { scene, now, time: 0 }
    }

    fn turn(&mut self, angle: f64) {
        self.time += 16;
        self.scene.input(&wheel(Point::new(8., 10.), angle, None, ScrollPhase::None, self.time));
        self.scene.frame(self.now + Duration::from_millis(self.time));
    }

    fn send(&mut self, phase: ScrollPhase, dy: f64) -> bool {
        let pixels = (phase != ScrollPhase::None).then_some(Point::new(0., dy));
        let used = self.scene.input(&wheel(Point::new(8., 10.), dy * 3., pixels, phase, self.time));
        let frames = if pixels.is_some() { 1 } else { 32 };
        for _ in 0..frames {
            self.time += 16;
            self.scene.frame(self.now + Duration::from_millis(self.time));
        }
        used
    }
}

fn offset(o: &Obj) -> f64 {
    Mount::<Results>::of(o).tree.borrow().as_ref().unwrap().core().scroll_offset_f64("list").unwrap().1
}

#[test]
fn native_list_hands_wheel_and_touchpad_back_at_both_ends() {
    for phase in [ScrollPhase::None, ScrollPhase::Update] {
        let (engine, scene, root) = scene(
            &Offscreen::default(),
            r#"
            import QtQuick
            import Test.Native
            Flickable {
                id: view
                width: 60; height: 32; contentHeight: 160
                boundsBehavior: Flickable.StopAtBounds
                property alias list: list
                Results { id: list; width: 60; height: 32; count: 6; y: view.contentY }
            }
        "#,
        );
        let mut roll = Roll::new(&scene);
        let list = root.get_named("list").unwrap().as_object().unwrap();
        let outer = || root.get_named("contentY").unwrap().number();
        let pad = phase != ScrollPhase::None;
        let delta = if pad { 8. } else { 40. };
        if pad {
            roll.send(ScrollPhase::Begin, 0.);
        }
        for _ in 0..if pad { 5 } else { 1 } {
            assert!(roll.send(phase, -delta));
        }
        assert!((offset(&list) - 40.).abs() < 0.1, "{phase:?}: {}", offset(&list));
        assert_eq!(outer(), 0.);
        for _ in 0..if pad { 4 } else { 1 } {
            roll.send(phase, -delta);
        }
        let moved = outer();
        assert!(moved > 0., "{phase:?}");
        if pad {
            roll.send(ScrollPhase::End, 0.);
        }
        assert!(!root.get_named("dragging").unwrap().truthy());
        if pad {
            roll.send(ScrollPhase::Begin, 0.);
        }
        for _ in 0..if pad { 5 } else { 1 } {
            roll.send(phase, delta);
        }
        assert!(offset(&list) < 0.1);
        assert_eq!(outer(), moved);
        for _ in 0..if pad { 4 } else { 1 } {
            roll.send(phase, delta);
        }
        assert!(outer() < moved);
        if pad {
            roll.send(ScrollPhase::End, 0.);
        }
        assert!(!root.get_named("moving").unwrap().truthy(), "{phase:?}");
        root.destroy();
        engine.shut_down();
    }
}

#[test]
fn a_notch_scrolls_as_far_as_in_a_flickable() {
    let (engine, scene, root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Item {
            property alias list: list
            property alias contentY: view.contentY
            Results { id: list; width: 30; height: 32; count: 40 }
            Flickable { id: view; x: 30; width: 30; height: 32; contentHeight: 500 }
        }
    "#,
    );
    let mut roll = Roll::new(&scene);
    let list = root.get_named("list").unwrap().as_object().unwrap();
    for x in [8., 38.] {
        let pixels = cfg!(target_os = "linux").then_some(Point::new(0., -15.));
        scene.input(&wheel(Point::new(x, 10.), -120., pixels, ScrollPhase::None, roll.time));
    }
    for _ in 0..60 {
        roll.time += 16;
        scene.frame(roll.now + Duration::from_millis(roll.time));
    }
    assert_eq!(offset(&list).round(), 72.);
    assert_eq!(root.get_named("contentY").unwrap().number().round(), 72.);
    root.destroy();
    engine.shut_down();
}

#[test]
fn native_delegate_scrolls_with_list_view() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        ListView {
            width: 60; height: 32
            model: 40
            delegate: Pill { required property int index; width: 60; height: 16; lit: index % 2 === 0 }
        }
    "#,
    );
    let pixels = off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    assert_eq!(pixel(&pixels, 5, 6), [255; 4]);
    assert_eq!(pixel(&pixels, 5, 22), [0, 0, 0, 255]);
    let mut roll = Roll::new(&scene);
    assert!(roll.send(ScrollPhase::None, -40.));
    assert!(root.get_named("contentY").unwrap().number() > 0.);
    root.destroy();
    engine.shut_down();
}

class! {
    SCROLLER "Scroller": ITEM, mod scroller {
        state: |_| Mount::<Scroller>::create();
    }
}

pub(super) fn register(e: &Engine) {
    Record::register(e, "Test.Native");
    Paced::register(e, "Test.Native");
    e.register("Test.Native", &[], &[("Scroller", &SCROLLER)]);
    e.register_embedded(
        "Test.Native",
        "Page",
        "qrc:/Page.qml",
        r#"
        import QtQuick
        Flickable {
            implicitWidth: 60; implicitHeight: 32
            contentHeight: 72
            boundsBehavior: Flickable.StopAtBounds
            Rectangle { width: 60; height: 72; color: "red" }
        }
    "#,
    );
}

#[derive(QmlView)]
#[qml(instant, notch = 60.)]
struct Paced {}

impl Paced {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let list = rune::col().key("list").w_full().h_full().scroll(rune::ScrollSpec { stick_bottom: false });
        list.child(el().size(9., 900.))
    }
}

#[test]
fn a_view_sets_how_far_a_notch_goes() {
    let source = "import QtQuick\nimport Test.Native\nPaced { width: 60; height: 32 }";
    let (engine, scene, root) = scene(&Offscreen::default(), source);
    let mut roll = Roll::new(&scene);
    let mount = Mount::<Paced>::of(&root);
    for (angle, offset) in [(-120., 60.), (-120., 120.), (60., 90.)] {
        roll.turn(angle);
        let tree = mount.tree.borrow();
        assert_eq!(tree.as_ref().unwrap().core().scroll_offset_f64("list").unwrap().1, offset);
    }
    root.destroy();
    engine.shut_down();
}

struct Scroller(QmlElement);

impl View for Scroller {
    fn new(o: &Obj) -> Self {
        Self(Mount::<Self>::component(o, "page", "qrc:/Page.qml", &[]).unwrap())
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        let page = rune::col().w_full().h(112.).child(self.0.element());
        rune::col().key("outer").w_full().h_full().scroll(rune::ScrollSpec { stick_bottom: false }).child(page)
    }
}

#[test]
fn slot_hands_off_to_rune() {
    for phase in [ScrollPhase::None, ScrollPhase::Update] {
        let (engine, scene, root) =
            scene(&Offscreen::default(), "import QtQuick\nimport Test.Native\nScroller { width: 60; height: 32 }");
        let mut roll = Roll::new(&scene);
        let mount = Mount::<Scroller>::of(&root);
        let slot = mount.tree.borrow().as_ref().unwrap().state().0.object().clone();
        let outer = || mount.tree.borrow().as_ref().unwrap().core().scroll_offset_f64("outer").unwrap().1;
        let pad = phase != ScrollPhase::None;
        if pad {
            roll.send(ScrollPhase::Begin, 0.);
        }
        for _ in 0..if pad { 7 } else { 1 } {
            roll.send(phase, if pad { -8. } else { -40. });
        }
        assert_eq!(slot.get_named("contentY").unwrap().number(), 40., "{phase:?}");
        assert_eq!(outer(), 0., "{phase:?}");
        roll.send(if pad { ScrollPhase::Momentum } else { phase }, -8.);
        assert!(outer() > 0., "{phase:?}");
        if pad {
            roll.send(ScrollPhase::End, 0.);
        }
        root.destroy();
        engine.shut_down();
    }
}

#[derive(QmlView)]
#[qml(snapshot)]
struct Record {
    title: String,
    marked: bool,
}

impl Record {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let fill = if self.marked { Color::WHITE } else { Color::BLACK };
        row().fill(fill).child(rune::text(self.title.clone()).font(rune::TextStyle::new(10., 400.)))
    }
}

#[test]
fn list_owns_selection_drag_and_accessible_actions_across_reuse() {
    use dux_quick::access::{act, ask};
    use dux_scene::AccessAction;

    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        ListView {
            id: list
            width: 60; height: 32; focus: true
            model: 10000; reuseItems: true; cacheBuffer: 0
            property int grabbed: -1
            delegate: Item {
                id: entry
                required property int index
                width: 60; height: 16
                Accessible.name: "row " + index
                Accessible.role: Accessible.ListItem
                Accessible.selected: list.currentIndex === index
                Accessible.onPressAction: list.currentIndex = index
                Record {
                    anchors.fill: parent
                    title: "R" + entry.index
                    marked: list.currentIndex === entry.index
                }
                DragHandler {
                    target: null
                    onActiveChanged: if (active) list.grabbed = entry.index
                }
            }
            function lastPage() { positionViewAtEnd() }
        }
        "#,
    );
    scene.set_active(true);
    let frame = || off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    let initial = frame();
    assert_eq!(pixel(&initial, 55, 6), [255; 4]);
    let row_id = |name: &str| ask(&scene).nodes.iter().find(|n| n.name == name).unwrap().id;
    let first = row_id("row 0");
    assert!(scene.input(&key_press(0x0100_0015, Modifiers::NONE)));
    assert_eq!(pixel(&frame(), 55, 22), [255; 4]);
    assert!(ask(&scene).nodes.iter().any(|n| n.name == "row 1" && n.selected));
    engine.invoke(&root, "lastPage", &[]).unwrap().unwrap();
    frame();
    let last = row_id("row 9999");
    act(&scene, last, &AccessAction::Press);
    assert_eq!(pixel(&frame(), 55, 22), [255; 4]);
    assert!(ask(&scene).nodes.iter().any(|n| n.name == "row 9999" && n.selected));
    assert!(ask(&scene).nodes.iter().all(|n| n.id != first || n.name != "row 0" || n.offscreen));
    let modifiers = Modifiers::NONE;
    let button = Button::LEFT;
    let pos = Point::new(8., 22.);
    scene.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms: 500 });
    let pos = Point::new(48., 22.);
    scene.input(&InputEvent::PointerMove { pos, modifiers, time_ms: 530 });
    scene.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms: 560 });
    assert_eq!(root.get_named("grabbed").unwrap().number(), 9999.);
    root.destroy();
    engine.shut_down();
}

#[derive(QmlView)]
#[qml(instant)]
pub(super) struct Landing {
    count: i32,
}

impl Landing {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let rows = (0..self.count).map(|_| el().w_full().h(12.).hover(Color::WHITE).hit().on_press(|_: &mut Self| {}));
        rune::col().key("list").w_full().h_full().scroll(rune::ScrollSpec { stick_bottom: false }).children(rows)
    }
}

#[test]
fn a_notch_lands_at_once_in_an_instant_view() {
    let (engine, scene, root) =
        scene(&Offscreen::default(), "import Test.Native\nLanding { width: 60; height: 32; count: 20 }");
    let mut roll = Roll::new(&scene);
    let offset = || {
        let mount = Mount::<Landing>::of(&root);
        mount.tree.borrow().as_ref().unwrap().core().scroll_offset_f64("list").unwrap().1
    };
    roll.turn(-120.);
    assert_eq!(offset(), 72.);
    assert!(scene.frame(roll.now + Duration::from_millis(roll.time + 16)).is_none());
    engine.shut_down();
}

#[test]
fn a_hover_shows_and_goes_at_once_in_an_instant_view() {
    let (engine, scene, root) =
        scene(&Offscreen::default(), "import Test.Native\nLanding { width: 60; height: 32; count: 1 }");
    let start = Instant::now();
    scene.frame(start);
    for (time_ms, y) in [(16, 6.), (32, 26.)] {
        let pos = Point::new(8., y);
        scene.input(&InputEvent::PointerMove { pos, modifiers: Modifiers::NONE, time_ms });
        assert!(scene.frame(start + Duration::from_millis(time_ms)).is_some());
        assert!(Mount::<Landing>::is_resting(&root));
    }
    engine.shut_down();
}
