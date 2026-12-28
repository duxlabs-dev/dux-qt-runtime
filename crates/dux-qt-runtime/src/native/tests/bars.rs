use super::*;
use std::collections::HashSet;

pub(super) fn register(engine: &Engine) {
    Barred::register(engine, "Test.Native");
    Cards::register(engine, "Test.Native");
}

#[derive(QmlView)]
#[qml(instant, notch = 40., scroll_bar = "rows", method fn reveal(key: String))]
struct Barred {
    count: i32,
}

impl Barred {
    fn reveal(o: &Obj, key: String) {
        Mount::<Self>::update(o, |_, tx| tx.scroll_into_view_in("rows", key));
    }

    fn render(&self, _: &mut Cx<Self>) -> El {
        let row = |index: i32| el().key(index.to_string()).w_full().h(20.);
        rune::col()
            .key("rows")
            .w_full()
            .h_full()
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .children((0..self.count).map(row))
    }
}

const LIST: &str = r#"
    import QtQuick
    import Test.Native
    Item {
        width: 60; height: 32
        property alias list: list
        Barred { id: list; width: 60; height: 32; count: 1 }
    }
"#;

const OWN: &str = r#"
    import QtQuick
    import QtQuick.Controls
    Flickable {
        id: view
        property alias bar: bar
        property string told: ""
        onMovementStarted: told += "started "
        onMovementEnded: told += "ended "
        ScrollBar.vertical: ScrollBar {
            id: bar
            padding: 0
            width: 10
            minimumSize: 0.2
            contentItem: Rectangle { implicitWidth: 10 }
        }
    }
"#;

struct Stage {
    engine: Engine,
    scene: Scene,
    root: Obj,
    list: Obj,
    time: Cell<u64>,
}

impl Stage {
    fn new(own: Option<&'static str>) -> Self {
        let (engine, scene, root) = scene(&Offscreen::default(), LIST);
        dux_controls::register(&engine);
        if let Some(own) = own {
            engine.register_embedded("Test.Native", "Own", "qrc:/Own.qml", own);
            register_scroller(&engine, "qrc:/Own.qml");
        }
        scene.set_active(true);
        scene.frame(Instant::now());
        let list = root.get_named("list").unwrap().as_object().unwrap();
        Self { engine, scene, root, list, time: Cell::new(1000) }
    }

    fn fill(&self, count: i32) {
        self.list.set(self.list.ty().slot(Atom::new("count")).unwrap(), count);
        self.frame();
    }

    fn frame(&self) {
        self.scene.frame(Instant::now());
        self.scene.frame(Instant::now());
    }

    fn scroller(&self) -> Option<Obj> {
        Mount::<Barred>::scroller(&self.list, "rows")
    }

    fn offset(&self) -> f64 {
        let mount = Mount::<Barred>::of(&self.list);
        mount.tree.borrow().as_ref().unwrap().core().scroll_offset_f64("rows").unwrap().1
    }

    fn wheel(&self, angle: f64) {
        let time_ms = self.time.replace(self.time.get() + 16);
        self.scene.input(&wheel(Point::new(8., 10.), angle, None, ScrollPhase::None, time_ms));
        self.frame();
    }

    fn drag(&self, from: f64, to: f64) {
        let (button, modifiers, time_ms) = (Button::LEFT, Modifiers::NONE, 2000);
        let at = |y| Point::new(55., y);
        self.scene.input(&InputEvent::PointerMove { pos: at(from), modifiers, time_ms });
        self.scene.input(&InputEvent::PointerPress { pos: at(from), button, modifiers, time_ms });
        self.scene.input(&InputEvent::PointerMove { pos: at(to), modifiers, time_ms });
        self.frame();
        self.scene.input(&InputEvent::PointerRelease { pos: at(to), button, modifiers, time_ms });
        self.frame();
    }

    fn close(self) {
        self.root.destroy();
        self.engine.shut_down();
    }
}

#[test]
fn a_list_shows_the_apps_own_bar() {
    let stage = Stage::new(Some(OWN));
    assert!(stage.scroller().is_none());
    stage.fill(8);
    let view = stage.scroller().unwrap();
    let bar = view.get_named("bar").unwrap().as_object().unwrap();
    assert_eq!((number(&bar, "size"), number(&bar, "position")), (0.2, 0.));

    stage.wheel(-120.);
    assert_eq!((stage.offset(), number(&view, "contentY")), (40., 40.));
    assert_eq!(number(&bar, "position"), 0.25);
    assert_eq!(view.get_named("told").unwrap().text().as_ref(), "started ");
    assert!(bar.get_named("active").unwrap().truthy());
    std::thread::sleep(Duration::from_millis(60));
    stage.engine.poll();
    assert_eq!(view.get_named("told").unwrap().text().as_ref(), "started ended ");
    assert!(!bar.get_named("active").unwrap().truthy());

    stage.drag(10., 20.);
    assert_eq!(stage.offset(), 90.);
    stage.drag(2., 2.);
    assert_eq!(stage.offset(), 0.);
    stage.wheel(-120.);
    assert_eq!(stage.offset(), 40.);
    stage.close();
}

#[test]
fn a_bar_follows_what_the_view_and_its_qml_do() {
    let stage = Stage::new(Some(OWN));
    stage.fill(8);
    let view = stage.scroller().unwrap();
    Barred::reveal(&stage.list, "7".into());
    stage.frame();
    assert_eq!((stage.offset(), number(&view, "contentY")), (128., 128.));
    assert_eq!(view.get_named("told").unwrap().text().as_ref(), "");
    view.set(view.ty().slot(Atom::new("contentY")).unwrap(), 30.);
    stage.frame();
    assert_eq!(stage.offset(), 30.);
    stage.fill(1);
    let bar = view.get_named("bar").unwrap().as_object().unwrap();
    assert_eq!((number(&bar, "size"), number(&bar, "position")), (1., 0.));
    stage.close();
}

#[test]
fn a_list_has_the_bar_of_controls_without_one_of_the_app() {
    let stage = Stage::new(None);
    stage.fill(8);
    let bars = item::children(&stage.scroller().unwrap());
    assert!(bars.iter().any(|bar| bar.get_named("size").is_some_and(|size| size.number() == 0.2)));
    stage.close();
}

#[derive(QmlView)]
#[qml(instant, notch = 1.)]
struct Cards {
    fade: f32,
}

impl Cards {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let card = |index: usize| {
            let inside = el().w_full().h_full().fill(Color::WHITE);
            let look = el().key(index.to_string()).w_full().h(24.).radius(9.).clip_rounded(9.);
            look.border(2., Color::srgb(0x0000ff)).child(inside)
        };
        rune::col()
            .key("cards")
            .w_full()
            .h_full()
            .gap(4.)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .scroll_fade(rune::ScrollFade::strength(self.fade).with_end(rune::ScrollFade::strength(0.)))
            .children((0..4).map(card))
    }
}

/// The most a half covered pixel loses.
const CLIPPED_TWICE: u8 = 51;

#[test]
fn bordered_cards_keep_their_corners_as_a_fading_edge_cuts_them() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 60; height: 96; color: "black"
            Cards { width: 30; height: 96; fade: 8 }
            Cards { x: 30; width: 30; height: 96; fade: 0 }
        }
    "#,
    );
    scene.set_size(Size::new(60., 96.));
    scene.frame(Instant::now());
    let views = item::children(&root);
    let mut looks = HashSet::new();
    for step in 0..60 {
        for x in [10., 40.] {
            scene.input(&wheel(Point::new(x, 20.), -120., None, ScrollPhase::None, step * 16));
        }
        let Some(frame) = scene.frame(Instant::now()) else { continue };
        assert!(views.iter().all(|view| view.flag(item::item::VISIBLE)), "gone after {step} steps");
        let p = off.render(&frame, 1.).unwrap();
        looks.insert((20..70).map(|y| pixel(&p, 45, y)).collect::<Vec<_>>());
        for (x, y) in (0..30).flat_map(|x| (20..70).map(move |y| (x, y))) {
            let (faded, plain) = (pixel(&p, x, y), pixel(&p, x + 30, y));
            assert!(
                faded.iter().zip(plain).all(|(a, b)| a.abs_diff(b) <= CLIPPED_TWICE),
                "{step} {x} {y}: {faded:?} {plain:?}"
            );
        }
    }
    assert!(looks.len() > 1, "the wheel moved nothing");
    root.destroy();
    engine.shut_down();
}

#[test]
fn a_flickable_of_the_app_takes_the_place_of_the_bar() {
    let stage = Stage::new(None);
    stage.fill(8);
    let bar = stage.scroller().unwrap();
    let own = Obj::of(&stage.engine, &dux_quick::flickable::FLICKABLE);
    own.set_parent(Some(&stage.root));
    Mount::<Barred>::scroll_in(&stage.list, "rows", &own);
    stage.frame();
    stage.engine.poll();
    assert!(bar.is_destroyed());
    assert!(stage.scroller().is_some_and(|now| now == own));
    stage.close();
}
