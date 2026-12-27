use dux_native::rune::{App, AppHandle, AppSpec, KeyPolicy, OverlayHandle, OverlayOptions, OverlaySpec};
use dux_scene::DropEvent;

use super::*;

struct Notes {
    desk: AppHandle<()>,
    me: Option<OverlayHandle<Notes>>,
    rows: Vec<Color>,
    has_keys: bool,
    edit: rune::edit::TextEdit,
}

struct Question {
    asker: OverlayHandle<Notes>,
    me: Option<OverlayHandle<Question>>,
}

fn notes(state: &Notes, cx: &mut Cx<Notes>) -> El {
    let rows = state.rows.iter().map(|&shade| el().size(20., 8.).fill(shade));
    let paper = if cx.system_dark() { Color::srgb_u8(0, 255, 0) } else { Color::srgb_u8(0, 0, 255) };
    let empty = el().size(20., 8.).fill(paper).role("button").label("Clear").on_press(ask);
    let field = rune::text_input(&state.edit, rune::TextStyle::new(8., 400.))
        .key("search")
        .label("Search")
        .single_line()
        .size(20., 8.)
        .on_edit(|s: &mut Notes| &mut s.edit);
    let hears_keys = |s: &mut Notes, has_keys, _: &mut rune::Tx| s.has_keys = has_keys;
    rune::col().items_start().child(empty).child(field).children(rows).on_window_focus(hears_keys)
}

fn paint_row(state: &mut Notes, tx: &mut rune::Tx) {
    tx.instant();
    state.rows.push(Color::srgb_u8(255, 0, 0));
}

fn clear(state: &mut Notes, tx: &mut rune::Tx) {
    tx.instant();
    state.rows.clear();
}

fn ask(state: &mut Notes) {
    let asker = state.me.clone().unwrap();
    let question =
        state.desk.overlay(|| (OverlaySpec::new("question", (10., 10.), question), Question { asker, me: None }));
    let me = question.clone();
    question.update(|s, _| s.me = Some(me));
    question.show();
}

fn question(_: &Question, _: &mut Cx<Question>) -> El {
    el().size(10., 10.).fill(Color::srgb_u8(255, 0, 0)).on_press(|s: &mut Question| {
        s.asker.update(clear);
        s.me.as_ref().unwrap().close();
    })
}

fn open(desk: &AppHandle<()>) -> OverlayHandle<Notes> {
    let app = desk.clone();
    let handle = desk.overlay(|| {
        let spec = OverlaySpec::new("notes", (40., 24.), notes)
            .interactive(true)
            .options(OverlayOptions { keys: KeyPolicy::Exclusive, ..Default::default() });
        (spec, Notes { desk: app, me: None, rows: Vec::new(), has_keys: false, edit: rune::edit::TextEdit::new("") })
    });
    let me = handle.clone();
    handle.update(|s, _| s.me = Some(me));
    handle
}

fn desk() -> (AppHandle<()>, Rc<Surfaces>) {
    let app = App::new(AppSpec::new("desk", (1., 1.), || (), |_, _| el()));
    (app.handle(), Surfaces::of(app))
}

fn stage(off: &Offscreen, surfaces: &Rc<Surfaces>, qml: &'static str) -> (Engine, Scene, Obj) {
    let engine = Engine::new(Document(qml));
    engine.provide(Rc::new(Host::new(Desktop::with_renderer(off.text(), 1., GraphicsApi::Unknown))));
    dux_quick::register(&engine);
    surfaces.register(&engine, "Test.Native");
    let scene = Scene::new(&engine);
    scene.set_size(Size::new(60., 32.));
    scene.set_visibility(2);
    let root = engine.create("file:///Main.qml").unwrap();
    item::set_parent_item(&root, Some(scene.content()));
    scene.set_active(true);
    (engine, scene, root)
}

const STAGE: &str = r#"
    import QtQuick
    import Test.Native
    Item {
        width: 60; height: 32
        RuneSurface { id: notes; name: "notes"; width: implicitWidth; height: implicitHeight; focus: wantsKeys }
        RuneSurface { name: "question"; x: 44; width: implicitWidth; height: implicitHeight; visible: shown }
    }
"#;

fn is_shown(o: &Obj) -> bool {
    o.get_named("shown").unwrap().truthy()
}

fn colour(off: &Offscreen, scene: &Scene, x: u32, y: u32) -> [u8; 4] {
    scene.mark();
    let frame = scene.frame(Instant::now()).unwrap();
    pixel(&off.render(&frame, 1.).unwrap(), x, y)
}

const BLUE: [u8; 4] = [0, 0, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

#[test]
fn an_app_opens_its_windows_in_items_and_a_worker_fills_them() {
    let off = Offscreen::default();
    let (desk, surfaces) = desk();
    let (engine, scene, root) = stage(&off, &surfaces, STAGE);
    let [notes, question] = &item::children(&root)[..] else { panic!() };
    engine.poll();
    let blank = colour(&off, &scene, 5, 4);

    let handle = open(&desk);
    engine.poll();
    assert!(!is_shown(notes), "an overlay waits for show()");
    handle.show();
    handle.request_keys();
    engine.poll();
    assert!(is_shown(notes));
    assert!(notes.get_named("wantsKeys").unwrap().truthy());
    assert_eq!(item::local_rect(notes), Rect::new(0., 0., 40., 24.));
    assert_eq!(colour(&off, &scene, 5, 4), BLUE);
    notes.set(notes.ty().slot(dux_engine::Atom::new("dark")).unwrap(), true);
    assert_eq!(colour(&off, &scene, 5, 4), GREEN);
    notes.set(notes.ty().slot(dux_engine::Atom::new("dark")).unwrap(), false);
    assert_eq!(colour(&off, &scene, 5, 4), BLUE);
    assert_eq!(colour(&off, &scene, 5, 20), blank);

    let worker = handle.clone();
    std::thread::spawn(move || worker.update(paint_row)).join().unwrap();
    engine.poll();
    assert_eq!(colour(&off, &scene, 5, 20), RED);

    click(&scene, Point::new(5., 4.), 2);
    engine.poll();
    assert!(is_shown(question));
    assert_eq!(colour(&off, &scene, 49, 5), RED);
    click(&scene, Point::new(49., 5.), 2);
    engine.poll();
    assert!(!is_shown(question));
    assert_eq!(colour(&off, &scene, 49, 5), blank);
    assert_eq!(colour(&off, &scene, 5, 20), blank);

    handle.hide();
    engine.poll();
    assert!(!is_shown(notes) && !notes.get_named("wantsKeys").unwrap().truthy());
    assert_eq!(colour(&off, &scene, 5, 4), blank);
    handle.close();
    engine.poll();
    assert!(Mount::<super::super::surfaces::Surface>::of(notes).tree.borrow().is_none());
    engine.shut_down();
}

#[test]
fn a_hosted_field_takes_text_and_the_reader_finds_its_button() {
    let off = Offscreen::default();
    let (desk, surfaces) = desk();
    let (engine, scene, root) = stage(&off, &surfaces, STAGE);
    let handle = open(&desk);
    handle.show();
    handle.request_keys();
    handle.update(|_, tx| tx.focus_when_shown("search", false));
    engine.poll();
    let [notes, question] = &item::children(&root)[..] else { panic!() };
    scene.frame(Instant::now());
    scene.frame(Instant::now());
    assert_eq!(scene.focus_item().as_ref(), Some(notes));
    assert!(scene.input(&InputEvent::Ime(ImeEvent::Commit("か".into()))));
    assert_eq!(scene.ime().unwrap().text, "か");
    let tree = dux_quick::access::ask(&scene);
    let button = tree.nodes.iter().find(|n| n.name == "Clear").unwrap();
    assert_eq!(button.role, dux_quick::access::role::BUTTON);
    dux_quick::access::act(&scene, button.id, &dux_scene::AccessAction::Press);
    engine.poll();
    assert!(is_shown(question));

    let state = || {
        let (send, answer) = std::sync::mpsc::channel();
        handle.update(move |s, _| send.send((s.has_keys, s.edit.text.to_string())).unwrap());
        engine.poll();
        answer.recv().unwrap()
    };
    assert_eq!(state(), (true, "か".into()));
    scene.set_active(false);
    engine.poll_events();
    scene.frame(Instant::now());
    assert!(!state().0);
    scene.set_active(true);
    scene.frame(Instant::now());
    assert!(scene.input(&InputEvent::Ime(ImeEvent::Commit("き".into()))));
    scene.frame(Instant::now());
    assert_eq!(state(), (true, "かき".into()));
    let (pos, format) = (Point::new(18., 12.), "text/plain;charset=utf-8");
    assert!(scene.input(&InputEvent::Drop(DropEvent::Enter { pos, formats: vec![format.into()], actions: 1 })));
    scene.input(&InputEvent::Drop(DropEvent::Drop { pos, data: vec![(format.into(), b"drop".to_vec())], action: 1 }));
    scene.frame(Instant::now());
    assert!(scene.frame(Instant::now()).is_some());
    assert!(state().1.contains("drop"));
    engine.shut_down();
}

#[test]
fn a_reload_hands_the_open_window_to_the_next_generation() {
    let off = Offscreen::default();
    let (desk, surfaces) = desk();
    let (old, before, first) = stage(&off, &surfaces, STAGE);
    let handle = open(&desk);
    handle.show();
    handle.request_keys();
    handle.update(paint_row);
    handle.update(|_, tx| tx.focus_when_shown("search", false));
    old.poll();
    assert!(is_shown(&item::children(&first)[0]));
    before.frame(Instant::now());
    before.frame(Instant::now());
    assert!(before.input(&InputEvent::Ime(ImeEvent::Commit("half a w".into()))));

    let (new, scene, second) = stage(&off, &surfaces, STAGE);
    first.destroy();
    old.shut_down();
    new.poll();
    assert!(is_shown(&item::children(&second)[0]));
    assert_eq!(colour(&off, &scene, 5, 20), RED);
    assert!(scene.input(&InputEvent::Ime(ImeEvent::Commit("ord".into()))));
    assert_eq!(scene.ime().unwrap().text, "half a word");
    handle.update(clear);
    new.poll();
    assert_ne!(colour(&off, &scene, 5, 20), RED);
    new.shut_down();
}

fn card(open: &bool, _: &mut Cx<bool>) -> El {
    let fade = rune::Curve::Tween { duration: 0.2, easing: rune::Easing::Linear };
    el().size(40., 24.).fill(Color::srgb_u8(255, 0, 0)).opacity(if *open { 1. } else { 0. }).opacity_motion(fade)
}

#[test]
fn what_an_app_opens_fades_in_once_it_was_presented() {
    let off = Offscreen::default();
    let (desk, surfaces) = desk();
    let (engine, scene, _root) = stage(&off, &surfaces, STAGE);
    let blank = colour(&off, &scene, 5, 4);
    let handle = desk.overlay(|| (OverlaySpec::new("notes", (40., 24.), card), false));
    let (tell, told) = std::sync::mpsc::channel();
    handle.show();
    handle.after_presented(move |open, outcome, tx| {
        *open = outcome.is_presented();
        tell.send(*open).unwrap();
        tx.animated();
    });
    engine.poll();
    assert_eq!(colour(&off, &scene, 5, 4), blank);
    assert!(told.try_recv().is_err());

    let start = Instant::now();
    let after = |ms| scene.frame(start + Duration::from_millis(ms));
    after(16);
    assert!(told.try_recv().unwrap());
    let mut faded = false;
    let mut last = blank;
    for turn in 2..=20 {
        if let Some(frame) = after(turn * 16) {
            last = pixel(&off.render(&frame, 1.).unwrap(), 5, 4);
            faded |= last != blank && last != RED;
        }
    }
    assert!(faded);
    assert_eq!(last, RED);
    engine.shut_down();
}

#[test]
fn hiding_an_overlay_discards_its_pending_frame() {
    let off = Offscreen::default();
    let (desk, surfaces) = desk();
    let (engine, scene, _root) = stage(&off, &surfaces, STAGE);
    let handle = open(&desk);
    let (tell, told) = std::sync::mpsc::channel();
    handle.show();
    handle.after_presented(move |_, outcome, _| tell.send(outcome.is_discarded()).unwrap());
    engine.poll();
    scene.frame(Instant::now());
    assert!(told.try_recv().is_err());
    handle.hide();
    engine.poll();
    assert!(told.try_recv().unwrap());
    engine.shut_down();
}
