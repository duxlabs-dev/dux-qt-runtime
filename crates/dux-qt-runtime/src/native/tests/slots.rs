use super::*;

const LIST: &str = "list";

pub(super) fn register(engine: &Engine) {
    Chapters::register(engine, "Test.Native");
    Rounded::register(engine, "Test.Native");
    engine.register_embedded(
        "Test.Native",
        "Tall",
        "qrc:/Tall.qml",
        r#"
        import QtQuick
        Column {
            required property int count
            Repeater { model: 5; Item { width: 30; height: 20; activeFocusOnTab: true } }
        }
    "#,
    );
}

#[derive(QmlView)]
#[qml(instant, method fn publish(first: i32, count: i32), method fn scroll_to(y: f64))]
pub(super) struct Chapters {
    fade: f32,
    blur: f32,
    bare: bool,
    tall: bool,
    #[qml(local)]
    headers: Vec<(i32, QmlElement)>,
}

impl Chapters {
    fn publish(o: &Obj, first: i32, count: i32) {
        let wanted = first..first + count;
        let known: Vec<i32> =
            Mount::<Self>::inspect(o, |s| s.headers.iter().map(|(id, _)| *id).collect()).unwrap_or_default();
        let file = if o.get_named("tall").unwrap().truthy() { "qrc:/Tall.qml" } else { "qrc:/Tile.qml" };
        let made: Vec<_> = wanted
            .clone()
            .filter(|id| !known.contains(id))
            .map(|id| {
                let inputs = [("count", Value::Number(f64::from(id)))];
                (id, Mount::<Self>::component(o, &format!("header-{id}"), file, &inputs).unwrap())
            })
            .collect();
        Mount::<Self>::update(o, |s, tx| {
            tx.instant();
            s.headers.retain(|(id, _)| wanted.contains(id));
            s.headers.extend(made);
            s.headers.sort_by_key(|(id, _)| *id);
        });
    }

    fn scroll_to(o: &Obj, y: f64) {
        Mount::<Self>::update(o, |_, tx| {
            tx.live_only();
            tx.scroll_to_instant_f64(LIST, 0., y);
        });
    }

    fn render(&self, _: &mut Cx<Self>) -> El {
        let chapters = self.headers.iter().map(|(id, header)| {
            let body = el().w_full().h(10.).fill(Color::WHITE);
            let native = el().w_full().h(20.).fill(Color::srgb(if *id == 7 { 0xff0000 } else { 0x0000ff }));
            let header = if self.bare { native } else { header.element() };
            rune::col()
                .key(id.to_string())
                .w_full()
                .child(if self.tall { header } else { header.w_full().sticky_top(0.) })
                .child(body)
        });
        let list = rune::col().key(LIST).w_full().h_full().scroll(rune::ScrollSpec { stick_bottom: false });
        let list =
            if self.fade > 0. { list.scroll_fade(rune::ScrollFade::strength(self.fade).blur(self.blur)) } else { list };
        list.children(chapters)
    }
}

const STAGE: &str = r#"
    import QtQuick
    import Test.Native
    Rectangle {
        width: 60; height: 32; color: "black"
        property alias list: list
        Chapters { id: list; width: 40; height: 32 }
    }
"#;

fn headers(list: &Obj) -> Vec<Obj> {
    Mount::<Chapters>::inspect(list, |s| s.headers.iter().map(|(_, h)| h.object().clone()).collect()).unwrap()
}

fn publish(engine: &Engine, list: &Obj, first: i32, count: i32) {
    let args = [Value::Number(first.into()), Value::Number(count.into())];
    engine.invoke(list, "publish", &args).unwrap().unwrap();
}

#[test]
fn slots_come_and_go() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(&off, STAGE);
    let list = root.get_named("list").unwrap().as_object().unwrap().clone();
    let slots = || item::children(&list).len();
    publish(&engine, &list, 6, 2);
    let p = off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    assert_eq!(pixel(&p, 5, 10), [0, 0, 255, 255]);
    assert_eq!(pixel(&p, 5, 25), [255, 255, 255, 255]);
    assert_eq!(pixel(&p, 5, 31), [255, 0, 0, 255]);
    let before = headers(&list);
    assert_eq!(slots(), 4);

    publish(&engine, &list, 7, 2);
    let after = headers(&list);
    assert_eq!(after[0], before[1]);
    engine.poll();
    assert!(before[0].is_ending() && !before[1].is_ending());
    assert_eq!(slots(), 4);
    let p = off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    assert_eq!(pixel(&p, 5, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&p, 5, 31), [0, 0, 255, 255]);

    for round in 0..40 {
        publish(&engine, &list, round * 5, 3);
        engine.poll();
        scene.frame(Instant::now());
    }
    assert_eq!(slots(), 6);
    assert!(!list.state::<Mount<Chapters>>().unwrap().failed.get());
    root.destroy();
    assert!(after[1].is_ending());
    engine.shut_down();
}

#[test]
fn a_slot_sticks_and_scrolls_under_a_fade() {
    let off = Offscreen::default();
    for (fade, blur) in [(0., 0.), (8., 0.), (8., 2.)] {
        let (engine, scene, root) = scene(&off, STAGE);
        let list = root.get_named("list").unwrap().as_object().unwrap().clone();
        for (name, value) in [("fade", fade), ("blur", blur)] {
            list.set(list.ty().slot(dux_engine::Atom::new(name)).unwrap(), value);
        }
        publish(&engine, &list, 6, 4);
        scene.frame(Instant::now()).unwrap();
        engine.invoke(&list, "scrollTo", &[Value::Number(5.)]).unwrap().unwrap();
        let p = off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
        assert!(!Mount::<Chapters>::of(&list).failed.get());
        let place = |key| Mount::<Chapters>::place_of(&list, key).map(|r| (r.y, r.h));
        assert_eq!(place("7"), Some((25., 30.)));
        assert_eq!(place("absent"), None);
        assert_eq!(pixel(&p, 5, 1), [0, 0, 255, 255]);
        assert_eq!(pixel(&p, 5, 15), [0, 0, 255, 255]);
        assert_eq!(pixel(&p, 5, 22), [255, 255, 255, 255]);
        root.destroy();
        engine.shut_down();
    }
}

#[test]
fn qml_in_a_list_fades_like_a_native_row() {
    let off = Offscreen::default();
    for (scale, width) in [(1., 12.), (1.5, 9.), (2., 200.)] {
        let picture = |bare: bool, y: f64| {
            let (engine, scene, root) = scene(&off, STAGE);
            scene.set_scale(scale);
            let list = root.get_named("list").unwrap().as_object().unwrap().clone();
            for (name, value) in [("fade", Value::Number(width)), ("bare", Value::Bool(bare))] {
                list.set(list.ty().slot(dux_engine::Atom::new(name)).unwrap(), value);
            }
            publish(&engine, &list, 6, 4);
            scene.frame(Instant::now()).unwrap();
            engine.invoke(&list, "scrollTo", &[Value::Number(y)]).unwrap().unwrap();
            let p = off.render(&scene.frame(Instant::now()).unwrap(), scale).unwrap();
            assert!(!Mount::<Chapters>::of(&list).failed.get());
            root.destroy();
            engine.shut_down();
            p
        };
        for y in [0., 3., 11., 24., 37.] {
            let (qml, native) = (picture(false, y), picture(true, y));
            let far = qml.rgba.iter().zip(native.rgba.iter()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(far <= 3, "scale {scale}, fade {width}, at {y}: {far}");
        }
    }
}

fn in_view(list: &Obj, o: &Obj, height: f64) -> bool {
    if Mount::<Chapters>::of(list).is_out_of_view(o) {
        return false;
    }
    let r = item::to_scene(o).map_rect(item::local_rect(o));
    r.y >= 0. && r.bottom() <= height
}

fn tab_through(scene: &Scene, list: &Obj, stops: &[Obj], height: f64) {
    focus::force(&stops[0], focus::OTHER);
    for (back, stops) in [(false, stops.iter().collect::<Vec<_>>()), (true, stops.iter().rev().collect())] {
        for (at, stop) in stops.iter().enumerate().skip(1) {
            assert!(scene.input(&tab(back)));
            assert_eq!(scene.focus_item().as_ref(), Some(*stop), "{at}, back: {back}");
            assert!(in_view(list, stop, height), "{at}, back: {back}");
        }
    }
}

#[test]
fn tab_scrolls_inside_a_slot_larger_than_the_list() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 40; height: 60
            property alias list: list
            Chapters { id: list; width: 40; height: 60; tall: true }
        }
    "#,
    );
    scene.set_size(Size::new(40., 60.));
    let list = root.get_named("list").unwrap().as_object().unwrap().clone();
    publish(&engine, &list, 0, 3);
    scene.frame(Instant::now()).unwrap();
    let rows = |h: &Obj| item::children(h).into_iter().filter(|c| c.flag(item::item::ACTIVE_FOCUS_ON_TAB));
    let stops: Vec<Obj> = headers(&list).iter().flat_map(rows).collect();
    assert_eq!(stops.len(), 15);
    tab_through(&scene, &list, &stops, 60.);
    root.destroy();
    engine.shut_down();
}

#[test]
fn slots_out_of_view_stay_visible_and_tab_scrolls_to_them() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 40; height: 60; color: "black"
            property alias list: list
            Chapters { id: list; width: 40; height: 60 }
        }
    "#,
    );
    scene.set_size(Size::new(40., 60.));
    let list = root.get_named("list").unwrap().as_object().unwrap().clone();
    publish(&engine, &list, 0, 12);
    off.show(&mut None, &scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    let all = headers(&list);
    assert!(all.iter().all(|h| h.flag(item::item::VISIBLE)));
    assert!(!in_view(&list, &all[9], 60.));
    tab_through(&scene, &list, &all, 60.);
    root.destroy();
    engine.shut_down();
}

#[derive(QmlView)]
#[qml(instant)]
pub(super) struct Rounded {
    bare: bool,
    ink: f32,
    #[qml(local)]
    at: [f32; 3],
    #[qml(local)]
    slot: Option<QmlElement>,
}

impl Rounded {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let slot = match &self.slot {
            Some(slot) if !self.bare => slot.element(),
            _ => el().fill(Color::srgb(0x0000ff)),
        };
        let [x, y, wide] = self.at;
        let slot = slot.absolute(x, y).size(wide, 20.);
        el().child(el().absolute(4., 4.).size(24., 24.).clip_rounded(9.).fill(Color::WHITE).child(if self.ink < 1. {
            slot.opacity(self.ink)
        } else {
            slot
        }))
    }
}

#[test]
fn a_rounded_clip_cuts_qml_like_a_native_element() {
    let off = Offscreen::default();
    let picture = |bare: bool, ink: f32, at: [f32; 3], scale: f64| {
        let (engine, scene, root) = scene(
            &off,
            r#"
            import QtQuick
            import Test.Native
            Rectangle {
                width: 32; height: 32; color: "black"
                property alias view: view
                Rounded { id: view; anchors.fill: parent }
            }
        "#,
        );
        scene.set_scale(scale);
        let view = root.get_named("view").unwrap().as_object().unwrap().clone();
        let inputs = [("count", Value::Number(6.))];
        let slot = Mount::<Rounded>::component(&view, "slot", "qrc:/Tile.qml", &inputs).unwrap();
        Mount::<Rounded>::update(&view, |s, _| {
            (s.bare, s.ink, s.at, s.slot) = (bare, ink, at, Some(slot));
        });
        let p = off.render(&scene.frame(Instant::now()).unwrap(), scale).unwrap();
        assert!(!Mount::<Rounded>::of(&view).failed.get());
        root.destroy();
        engine.shut_down();
        p
    };
    let all = [[0., 0., 24.], [0., 10., 24.], [1., 1., 22.], [2., -8., 9.], [9., 2., 6.]];
    for (at, scale, ink) in all.into_iter().flat_map(|at| [(at, 1., 1.), (at, 2., 1.), (at, 1.5, 0.5)]) {
        let (qml, native) = (picture(false, ink, at, scale), picture(true, ink, at, scale));
        let far = qml.rgba.iter().zip(native.rgba.iter()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(far <= 12, "{at:?} at {scale}, ink {ink}: {far}");
    }
}

#[test]
fn a_slot_that_is_not_painted_has_its_size() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Item { width: 32; height: 32; property alias view: view; Rounded { id: view; anchors.fill: parent } }
    "#,
    );
    let view = root.get_named("view").unwrap().as_object().unwrap().clone();
    let slot = Mount::<Rounded>::component(&view, "slot", "qrc:/Tile.qml", &[("count", Value::Number(6.))]).unwrap();
    let tile = slot.object().clone();
    Mount::<Rounded>::update(&view, |s, _| (s.at, s.slot) = ([0., 0., 17.], Some(slot)));
    scene.frame(Instant::now()).unwrap();
    assert!(tile.flag(item::item::VISIBLE));
    assert_eq!((tile.num(item::item::WIDTH), tile.num(item::item::HEIGHT)), (17., 20.));
    Mount::<Rounded>::update(&view, |s, _| s.at = [90., 0., 13.]);
    scene.frame(Instant::now()).unwrap();
    assert_eq!(tile.num(item::item::WIDTH), 13.);
    root.destroy();
    engine.shut_down();
}

#[test]
fn a_press_that_a_slot_does_not_take_leaves_the_focus_alone() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 32; height: 32
            property alias view: view
            property alias other: other
            Rounded { id: view; anchors.fill: parent }
            Item { id: other }
        }
    "#,
    );
    let (view, other) = (item_named(&root, "view"), item_named(&root, "other"));
    let slot = Mount::<Rounded>::component(&view, "slot", "qrc:/Tall.qml", &[("count", Value::Number(6.))]).unwrap();
    Mount::<Rounded>::update(&view, |s, _| (s.ink, s.at, s.slot) = (1., [0., 0., 24.], Some(slot)));
    scene.frame(Instant::now()).unwrap();
    focus::force(&other, focus::OTHER);
    let pos = Point::new(14., 14.);
    scene.input(&InputEvent::PointerPress { pos, button: Button::LEFT, modifiers: Modifiers::NONE, time_ms: 1000 });
    scene.frame(Instant::now());
    scene.input(&InputEvent::PointerRelease { pos, button: Button::LEFT, modifiers: Modifiers::NONE, time_ms: 1010 });
    assert_eq!(scene.focus_item(), Some(other));
    root.destroy();
    engine.shut_down();
}
