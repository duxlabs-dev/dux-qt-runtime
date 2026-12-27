mod bars;
mod buttons;
mod drags;
mod driven;
mod drops;
mod effects;
mod everyday;
mod failure;
mod lists;
mod outside;
mod panel;
mod pictures;
mod plugin;
mod qml_rows;
mod records;
mod reentry;
mod reload;
mod scroll;
mod services;
mod slots;
mod stills;
#[cfg(feature = "surfaces")]
mod surfaces;
mod tabs;
mod ticks;

use super::*;
use dux_engine::{Atom, Engine, Error, Source, class};
use dux_quick::{host::Host, item::ITEM, scene::Scene};
use dux_rune::{Offscreen, headless::Desktop};
use dux_scene::{GraphicsApi, Pixels};
use rune::{Color, el, row};
use std::sync::Arc;
use std::time::Instant;

class! {
    PILL "Pill": ITEM, mod pill {
        state: |_| Mount::<Pill>::create();
        props {
            ON "lit": Ty::Bool;
        }
    }
}

struct Pill(bool);

impl View for Pill {
    fn new(item: &Obj) -> Self {
        Self(item.flag(pill::ON))
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        row().items_start().fill(if self.0 { Color::WHITE } else { Color::BLACK }).child(el().size(24., 12.))
    }

    fn changed(&mut self, o: &Obj, slot: Slot) {
        if slot == pill::ON {
            self.0 = o.flag(slot);
        }
    }
}

struct Document(&'static str);

impl Source for Document {
    fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<Error>> {
        Ok(Arc::new(dux_qml::compile(url, self.0).unwrap()))
    }
}

fn scene(off: &Offscreen, qml: &'static str) -> (Engine, Scene, Obj) {
    let engine = Engine::new(Document(qml));
    engine.provide(Rc::new(Host::new(Desktop::with_renderer(off.text(), 1., GraphicsApi::Unknown))));
    dux_quick::register(&engine);
    plugin::register(&engine);
    scroll::register(&engine);
    engine.register("Test.Native", &[], &[("Form", &tabs::FORM)]);
    engine.register("Test.Native", &[], &[("Glass", &effects::GLASS)]);
    engine.register("Test.Native", &[], &[("Echo", &reentry::ECHO)]);
    failure::BrokenDial::register(&engine, "Test.Native");
    effects::Overhang::register(&engine, "Test.Native");
    Results::register(&engine, "Test.Native");
    scroll::Landing::register(&engine, "Test.Native");
    Themed::register(&engine, "Test.Native");
    register_theme(&engine, |o, text| {
        let quiet = o.get_named("quiet").unwrap().truthy();
        Theme {
            body: text_style(
                text,
                &FontSpec {
                    families: vec!["Test face".into()],
                    pixel_size: o.get_named("pixels").unwrap().number() as f32,
                    weight: 550,
                    features: vec![(*b"tnum", 1)],
                    ..Default::default()
                },
            ),
            icon: text_style(text, &FontSpec { axes: vec![(*b"FILL", 1.)], ..Default::default() }),
            reduced_motion: quiet,
            tokens: if quiet { Color::BLACK } else { Color::WHITE },
            ..Default::default()
        }
    });
    Preferences::register(&engine, "Test.Native");
    Status::register(&engine, "Test.Native");
    Symbol::register(&engine, "Test.Native");
    engine.register("Test.Native", &[], &[("HostView", &HOST)]);
    engine.register_embedded(
        "Test.Native",
        "Tile",
        "qrc:/Tile.qml",
        r#"
        import QtQuick
        Rectangle {
            id: tile
            required property int count
            implicitWidth: count === 7 ? 24 : 30
            implicitHeight: 20
            activeFocusOnTab: true
            color: count === 7 ? "red" : "blue"
            MouseArea { anchors.fill: parent; onClicked: tile.count++ }
        }
    "#,
    );
    Swatch::register(&engine, "Test.Native");
    Sliding::register(&engine, "Test.Native");
    Settled::register(&engine, "Test.Native");
    Chip::register(&engine, "Test.Native");
    Captions::register(&engine, "Test.Native");
    Outline::register(&engine, "Test.Native");
    #[cfg(target_os = "linux")]
    Paragraph::register(&engine, "Test.Native");
    Lines::register(&engine, "Test.Native");
    stills::register(&engine);
    bars::register(&engine);
    buttons::register(&engine);
    driven::register(&engine);
    drops::register(&engine);
    everyday::register(&engine);
    outside::register(&engine);
    lists::Roster::register(&engine, "Test.Native");
    qml_rows::register(&engine);
    slots::register(&engine);
    ticks::register(&engine);
    records::register(&engine);
    pictures::Framed::register(&engine, "Test.Native");
    pictures::StillFramed::register(&engine, "Test.Native");
    Entry::register(&engine, "Test.Native");
    engine.register("Test.Native", &[], &[("Pill", &PILL), ("Label", &LABEL), ("Field", &FIELD)]);
    let scene = Scene::new(&engine);
    scene.set_size(Size::new(60., 32.));
    scene.set_visibility(2);
    let root = engine.create("file:///Main.qml").unwrap();
    if item::is_item(&root) {
        item::set_parent_item(&root, Some(scene.content()));
    }
    (engine, scene, root)
}

fn pixel(p: &Pixels, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * p.width + x) * 4) as usize;
    p.rgba[at..at + 4].try_into().unwrap()
}

fn number(o: &Obj, name: &str) -> f64 {
    o.get_named(name).unwrap().number()
}

fn item_named(root: &Obj, name: &str) -> Obj {
    root.get_named(name).unwrap().as_object().unwrap().clone()
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[test]
fn trim_once_after_the_first_visible_tree() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Item {
            Pill { visible: false }
            Pill { visible: false }
        }"#,
    );
    scene.frame(Instant::now());
    assert!(engine.next_due().is_none());
    let children = item::children(&root);
    children[0].set(item::item::VISIBLE, true);
    scene.frame(Instant::now());
    assert!(engine.next_due().is_some());
    crate::generation::trim_heap(&engine);
    assert!(engine.next_due().is_none());
    children[1].set(item::item::VISIBLE, true);
    scene.frame(Instant::now());
    assert!(engine.next_due().is_none());
    engine.shut_down();
}

#[test]
fn between_siblings() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r##"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 60; height: 32; color: "red"
            Item {
                x: 4; y: 4; width: 20; height: 18; clip: true
                Pill { x: 4; y: 2; lit: true; opacity: 0.5 }
            }
            Rectangle { x: 14; width: 4; height: 32; color: "blue" }
        }
    "##,
    );
    let pill = item::children(&item::children(&root)[0])[0].clone();
    let frame = scene.frame(Instant::now()).unwrap();
    assert_eq!(item::local_rect(&pill), dux_scene::Rect::new(0., 0., 24., 12.));
    let p = off.render(&frame, 1.).unwrap();
    assert_eq!(pixel(&p, 5, 10), [255, 0, 0, 255]);
    assert!(matches!(pixel(&p, 10, 10), [254..=255, 127..=128, 127..=128, 255]));
    assert_eq!(pixel(&p, 15, 10), [0, 0, 255, 255]);
    assert_eq!(pixel(&p, 25, 10), [255, 0, 0, 255]);
    assert!(scene.frame(Instant::now()).is_none());
    pill.set(pill::ON, false);
    let next = scene.frame(Instant::now()).unwrap();
    assert!(!next.list.same_contents(&frame.list));
    let mut settled = next;
    let now = Instant::now();
    for tick in 1..=90 {
        let Some(next) = scene.frame(now + Duration::from_millis(tick * 16)) else { break };
        settled = next;
    }
    assert!(!clock::active(&engine));
    let p = off.render(&settled, 1.).unwrap();
    assert!(matches!(pixel(&p, 10, 10), [127..=128, 0, 0, 255]));
    assert!(scene.frame(Instant::now()).is_none());
    scene.set_scale(1.5);
    pill.set(item::item::WIDTH, 6.);
    pill.set(item::item::HEIGHT, 8.);
    let small = scene.frame(Instant::now()).unwrap();
    let p = off.render(&small, 1.5).unwrap();
    assert_eq!(p.width, 90);
    assert!(matches!(pixel(&p, 15, 12), [127..=128, 0, 0, 255]));
    assert_eq!(pixel(&p, 15, 23), [255, 0, 0, 255]);
    assert_eq!(pixel(&p, 30, 12), [255, 0, 0, 255]);
    assert!(scene.frame(Instant::now()).is_none());
    root.destroy();
    engine.shut_down();
}

class! {
    LABEL "Label": ITEM, mod label {
        state: |_| Mount::<Label>::create();
    }
}

struct Label;

impl View for Label {
    const SNAPSHOT: bool = true;

    fn new(_: &Obj) -> Self {
        Self
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        row().items_start().child(rune::text("Hi").font(rune::TextStyle::new(12., 400.)).color(Color::WHITE))
    }
}

#[cfg(target_os = "linux")]
#[derive(QmlView)]
struct Paragraph {
    #[qml(local)]
    body: String,
    #[qml(local)]
    font: Option<rune::TextStyle>,
}

#[cfg(target_os = "linux")]
impl Paragraph {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let style = self.font.unwrap_or_else(|| rune::TextStyle::new(12., 400.)).lh(16.);
        row().items_start().child(rune::text(self.body.clone()).font(style).nowrap().color(Color::WHITE))
    }
}

#[derive(QmlView)]
struct Sliding {
    title: String,
}

#[derive(QmlView)]
#[qml(instant)]
struct Settled {
    title: String,
}

fn cell(title: &str) -> El {
    let label = rune::text(title.to_owned()).font(rune::TextStyle::new(10., 400.)).color(Color::WHITE);
    row().w(60.).items_center().child(el().w(0.).grow(1.)).child(row().w(40.).justify_end().child(label.truncate()))
}

impl Sliding {
    fn render(&self, _: &mut Cx<Self>) -> El {
        cell(&self.title)
    }
}

impl Settled {
    fn render(&self, _: &mut Cx<Self>) -> El {
        cell(&self.title)
    }
}

#[test]
fn an_instant_view_rests_after_the_frame_that_changes_it() {
    let off = Offscreen::default();
    let rests = |name: &str| {
        let qml = format!("import QtQuick\nimport Test.Native\n{name} {{ width: 60; height: 16; title: \"12 kB\" }}");
        let (engine, scene, root) = scene(&off, Box::leak(qml.into_boxed_str()));
        scene.frame(Instant::now());
        root.set(root.ty().slot(dux_engine::Atom::new("title")).unwrap(), Value::str("7 B"));
        scene.frame(Instant::now());
        let rests = Mount::<Sliding>::is_resting(&root) && Mount::<Settled>::is_resting(&root);
        root.destroy();
        engine.shut_down();
        rests
    };
    assert!(rests("Settled"));
    assert!(!rests("Sliding"));
}

#[derive(QmlView)]
struct Lines {
    body: String,
}

impl Lines {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let style = rune::TextStyle::new(12., 400.).lh(16.);
        row().items_start().child(rune::text(self.body.clone()).font(style).nowrap())
    }
}

#[test]
fn fewer_lines_take_less_height() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 60; height: 64
            Lines { body: "a\nb\nc" }
            Lines { visible: false; body: "a\nb" }
        }
        "#,
    );
    let lines = &item::children(&root)[0];
    let hidden = &item::children(&root)[1];
    for o in [lines, hidden] {
        assert_eq!(o.num(item::item::IMPLICIT_HEIGHT), 0.);
        Mount::<Lines>::force_layout(o);
    }
    assert_eq!(lines.num(item::item::IMPLICIT_HEIGHT), 48.);
    assert_eq!(hidden.num(item::item::IMPLICIT_HEIGHT), 32.);
    let height = || {
        scene.frame(Instant::now());
        lines.num(item::item::IMPLICIT_HEIGHT)
    };
    assert_eq!(height(), 48.);
    for (body, tall) in [("a\nb", 32.), ("a", 16.), ("a\nb\nc", 48.), ("d", 16.)] {
        lines.set(lines.ty().slot(dux_engine::Atom::new("body")).unwrap(), Value::str(body));
        assert_eq!(height(), tall, "{body:?}");
    }
    root.destroy();
    engine.shut_down();
}

fn font_dir() -> std::path::PathBuf {
    std::env::var_os("DUX_TEST_FONTS").map(std::path::PathBuf::from).unwrap_or_else(|| {
        std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join("dux-rune/ref/dux-qml-common/DCommon/assets/fonts")
    })
}

#[test]
#[cfg(target_os = "linux")]
fn variable_font_uses_the_same_optical_size_as_quick() {
    let off = Offscreen::default();
    let text = off.text();
    let path = font_dir();
    text.add_font_file(&path.join("google-sans-flex/GoogleSansFlex.ttf")).unwrap();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 500; height: 150; color: "black"
            Paragraph { width: 240 }
            Text {
                x: 250
                width: 240
                text: "Studio 3 · The meeting starts in 10 minutes."
                font.family: "Google Sans Flex"
                font.pixelSize: 12
                wrapMode: Text.Wrap
            }
            Text {
                y: 60
                text: "Notes from the design review. The first page covers the reading list and progress."
                font: parent.children[1].font
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
            }
        }
        "#,
    );
    scene.set_size(Size::new(500., 150.));
    scene.frame(Instant::now());
    let native = &item::children(&root)[0];
    let label = &item::children(&root)[1];
    let body = label.get_named("text").unwrap().text();
    let mut font = FontSpec { families: vec!["Google Sans Flex".into()], pixel_size: 12., ..Default::default() };
    let lines = |font: &FontSpec| {
        let style = text_style(&*text, font);
        rune::text::measure_lines(&body, style, Some(240.)).len()
    };
    assert_eq!(label.get_named("lineCount").unwrap().number(), 1.);
    assert_eq!(f64::from(text_style(&*text, &font).line_height), label.num(item::item::IMPLICIT_HEIGHT));
    assert_eq!(lines(&font), 1);
    for width in [72., 108., 229.25, 240.] {
        label.set(item::item::WIDTH, width);
        let value = wrapped_text(&*text, &font, body.clone(), width, None).text;
        let count = label.get_named("lineCount").unwrap().number() as u32;
        assert_eq!(value.split('\n').count() as u32, count);
        native.set(item::item::WIDTH, width);
        let style = text_style(&*text, &font);
        assert!(Mount::<Paragraph>::update(native, |state, tx| {
            state.body = value;
            state.font = Some(style);
            tx.instant();
        }));
        let pixels = off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
        for line in 0..=count {
            let ink = (line * 16..line * 16 + 16).any(|y| (0..240).any(|x| pixel(&pixels, x, y)[0] > 80));
            assert_eq!(ink, line < count, "{width} {line}");
        }
    }
    let wrap = |value: &str, width, lines| wrapped_text(&*text, &font, value, width, lines);
    assert_eq!(wrap("α\n\nβ\n", 120., None).text, "α\n\nβ\n");
    let short_label = &item::children(&root)[2];
    let long = short_label.get_named("text").unwrap().text();
    for width in [72., 130., 172.] {
        short_label.set(item::item::WIDTH, width);
        let cut = wrap(&long, width, Some(2));
        let (first, last) = cut.text.split_once('\n').unwrap();
        let kept = last.strip_suffix('…').unwrap_or_else(|| panic!("{width} {:?}", cut.text));
        assert!(cut.truncated && short_label.get_named("truncated").unwrap().truthy());
        assert!(long.starts_with(&format!("{first}{kept}")), "{cut}", cut = cut.text);
        assert_eq!(rune::text::measure_lines(last, text_style(&*text, &font), Some(width as f32)).len(), 1);
    }
    let dotted = text.advance("aaaa…", &font);
    for (width, cut) in [(dotted + 1., "aaaa…"), (dotted - 1., "aaa…"), (dotted * 4., "aaaa")] {
        let line = wrap("aaaa\nbbbbbbbb", width, Some(1));
        assert_eq!((line.text.as_str(), line.truncated), (cut, true), "{width}");
    }
    let short = wrap(&long[..29], 229.25, Some(2));
    assert_eq!((short.text.as_str(), short.truncated), (&long[..29], false));
    font.axes.push((*b"opsz", 12.));
    assert_eq!(lines(&font), 2);
    root.destroy();
    engine.shut_down();
}

#[test]
fn two_trees_and_quick_text_in_one_pass() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 60; height: 32; color: "black"
            Label { width: 20; height: 24 }
            Label { x: 20; width: 20; height: 24 }
            Text { x: 40; text: "Hi"; color: "white"; font.pixelSize: 12 }
        }
    "#,
    );
    let frame = scene.frame(Instant::now()).unwrap();
    let p = off.render(&frame, 1.).unwrap();
    for x in [0, 20, 40] {
        assert!((x..x + 20).any(|x| (0..24).any(|y| pixel(&p, x, y)[0] > 80)), "{x}");
    }
    for y in 0..24 {
        for x in 0..20 {
            assert_eq!(pixel(&p, x, y), pixel(&p, x + 20, y));
        }
    }
    for o in &item::children(&root)[..2] {
        assert!(Mount::<Label>::of(o).tree.borrow().is_none());
    }
    assert_eq!(off.measure(&frame, 1.).unwrap().passes, 1);
    assert!(scene.frame(Instant::now()).is_none());
    engine.on_warning(|error| panic!("{error}"));
    scene.set_scale(1.5);
    let frame = scene.frame(Instant::now()).unwrap();
    let p = off.render(&frame, 1.5).unwrap();
    for x in [0, 30, 60] {
        assert!((x..x + 30).any(|x| (0..36).any(|y| pixel(&p, x, y)[0] > 80)), "{x}");
    }
    assert_eq!(off.measure(&frame, 1.5).unwrap().passes, 1);
    assert!(scene.frame(Instant::now()).is_none());
    root.destroy();
    engine.shut_down();
}

use dux_quick::focus;
use dux_scene::{Button, ImeEvent, InputEvent, KeyEvent, Modifiers, Point, ScrollPhase, TouchPhase};

class! {
    FIELD "Field": ITEM, mod field {
        state: |_| Mount::<Field>::create();
    }
}

struct Field {
    edit: rune::edit::TextEdit,
    presses: usize,
    wheel: f32,
}

impl View for Field {
    fn new(_: &Obj) -> Self {
        Self { edit: rune::edit::TextEdit::new(""), presses: 0, wheel: 0. }
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        let button = el()
            .size(14., 24.)
            .key("button")
            .role("button")
            .focusable(true)
            .hit()
            .cursor(rune::Cursor::Pointer)
            .on_press(|s: &mut Field| s.presses += 1)
            .on_wheel(|s: &mut Field, e: rune::WheelEvent, _| {
                s.wheel += e.dy;
                true
            });
        let field = rune::text_input(&self.edit, rune::TextStyle::new(12., 400.))
            .key("text")
            .single_line()
            .size(24., 24.)
            .on_edit(|s: &mut Field| &mut s.edit);
        row().items_start().child(button).child(field)
    }
}

fn tab(back: bool) -> InputEvent {
    key_press(0x0100_0001, if back { Modifiers::SHIFT } else { Modifiers::NONE })
}

fn key_press(key: u32, modifiers: Modifiers) -> InputEvent {
    InputEvent::Key(KeyEvent {
        pressed: true,
        key,
        text: String::new(),
        modifiers,
        repeat: false,
        scan_code: 0,
        plain: 0,
        time_ms: 10,
    })
}

fn wheel(pos: Point, angle: f64, pixels: Option<Point>, phase: ScrollPhase, time_ms: u64) -> InputEvent {
    let angle = Point::new(0., angle);
    InputEvent::Wheel { pos, angle, pixels, inverted: false, phase, modifiers: Modifiers::NONE, time_ms }
}

/// Whether both events were taken. The release also follows a press that nobody took.
fn click(scene: &Scene, pos: Point, time_ms: u64) -> bool {
    let (button, modifiers) = (Button::LEFT, Modifiers::NONE);
    let pressed = scene.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms });
    let released = scene.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms: time_ms + 4 });
    pressed && released
}

fn tap(scene: &Scene, pos: Point) {
    for (time_ms, phase) in [(4000, TouchPhase::Begin), (4040, TouchPhase::End)] {
        scene.input(&InputEvent::Touch { id: 8, phase, pos, pressure: 1., time_ms });
        scene.input(&InputEvent::TouchFrame);
    }
}

#[test]
fn traversal_and_composition() {
    let (engine, scene, root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 60; height: 32
            Item { activeFocusOnTab: true }
            Field { x: 4; width: 52; height: 28; activeFocusOnTab: true }
            Item { activeFocusOnTab: true }
        }
    "#,
    );
    let children = item::children(&root);
    let field = &children[1];
    scene.set_active(true);
    scene.frame(Instant::now()).unwrap();
    focus::force(&children[0], focus::OTHER);
    assert!(scene.input(&tab(false)));
    assert_eq!(scene.focus_item().as_ref(), Some(field));
    assert!(scene.input(&tab(false)));
    assert!(scene.ime().is_some());
    let preedit = ImeEvent::Preedit { text: "ka".into(), caret: Some(2) };
    assert!(scene.input(&InputEvent::Ime(preedit)));
    assert!(scene.ime().is_some_and(|i| i.composing));
    let mount = Mount::<Field>::of(field);
    assert_eq!(mount.tree.borrow().as_ref().unwrap().core().focused_preedit().unwrap().0, "ka");
    scene.frame(Instant::now());
    let preedit = scene.ime().unwrap();
    assert!(preedit.text.is_empty());
    assert!(preedit.caret.x >= 18.);
    assert!(scene.input(&InputEvent::Ime(ImeEvent::Commit("か".into()))));
    let state = scene.ime().unwrap();
    assert_eq!(state.text, "か");
    assert_eq!(state.cursor, 3);
    assert!(state.caret.x >= 18.);
    assert!(scene.input(&tab(false)));
    assert_eq!(scene.focus_item().as_ref(), Some(&children[2]));
    assert!(scene.ime().is_none());
    assert!(scene.input(&tab(true)));
    assert_eq!(scene.focus_item().as_ref(), Some(field));
    assert!(scene.ime().is_some());
    root.destroy();
    engine.shut_down();
}

#[test]
fn pointer_order_and_touch() {
    let (engine, scene, root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 60; height: 32
            property int count: 0
            MouseArea { anchors.fill: parent; onClicked: parent.count++ }
            Field { x: 4; width: 52; height: 28 }
            MouseArea { x: 4; width: 4; height: 28; onClicked: parent.count += 10 }
        }
    "#,
    );
    scene.set_active(true);
    scene.frame(Instant::now()).unwrap();
    let children = item::children(&root);
    let mount = Mount::<Field>::of(&children[1]);
    let presses = || mount.tree.borrow().as_ref().unwrap().state().presses;
    let pos = Point::new(12., 10.);
    let modifiers = Modifiers::NONE;
    assert!(scene.input(&InputEvent::PointerMove { pos, modifiers, time_ms: 1 }));
    assert_eq!(mount.tree.borrow().as_ref().unwrap().core().cursor(), rune::Cursor::Pointer);
    for (time_ms, x) in [(10, 5.), (1000, 12.), (2000, 52.)] {
        assert!(click(&scene, Point::new(x, 10.), time_ms));
    }
    assert_eq!(root.get_named("count").unwrap().number(), 11.);
    assert_eq!(presses(), 1);
    let wheel = |pos| wheel(pos, 120., Some(Point::new(0., 6.)), ScrollPhase::Update, 3000);
    assert!(scene.input(&wheel(pos)));
    scene.frame(Instant::now());
    assert_eq!(mount.tree.borrow().as_ref().unwrap().state().wheel, 6.);
    assert!(!scene.input(&wheel(Point::new(52., 10.))));
    tap(&scene, pos);
    scene.frame(Instant::now());
    assert_eq!(presses(), 2);
    root.destroy();
    engine.shut_down();
}

#[derive(QmlObject)]
#[qml(signal fn selected(index: i32), method fn choose(index: i32) -> i32)]
struct Status {
    current_index: i32,
    title: Rc<str>,
}

impl Status {
    fn choose(o: &Obj, index: i32) -> i32 {
        Self::selected(o, index);
        index + 1
    }
}

#[derive(QmlView)]
#[qml(signal fn picked(index: i32))]
struct Swatch {
    index: i32,
    theme_color: dux_scene::Color,
    #[qml(events)]
    events: Events,
}

impl Swatch {
    fn render(&self, _: &mut Cx<Self>) -> El {
        row().items_start().child(
            el().key("pick")
                .size(20., 20.)
                .fill(color(self.theme_color))
                .hit()
                .on_press(|s: &mut Self| s.picked(s.index)),
        )
    }
}

#[derive(QmlRow)]
struct Entry {
    #[qml(key)]
    uid: i32,
    label: Rc<str>,
}

#[test]
fn theme_and_reentrant_signal() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Item {
            id: root
            width: 60; height: 32
            property color token: "red"
            property int chosen: -1
            property int next: -1
            property Status service: Status {
                id: service
                onSelected: function(index) { root.chosen = index }
            }
            Swatch {
                themeColor: root.token
                index: service.currentIndex
                onPicked: function(index) {
                    root.next = service.choose(index)
                    root.token = "blue"
                    service.currentIndex++
                }
            }
        }
    "#,
    );
    let status = root.get_named("service").unwrap().as_object().unwrap();
    Status { current_index: 7, title: "Test".into() }.apply(&status);
    let first = scene.frame(Instant::now()).unwrap();
    let p = off.render(&first, 1.).unwrap();
    assert!(matches!(pixel(&p, 5, 5), [254..=255, 0, 0, 255]));
    assert!(click(&scene, Point::new(5., 5.), 2));
    assert_eq!(root.get_named("chosen").unwrap().number(), 7.);
    assert_eq!(root.get_named("next").unwrap().number(), 8.);
    assert_eq!(Status::from_qml(&status).current_index, 8);
    let swatch = item::children(&root)[0].clone();
    assert_eq!(Swatch::from_qml(&swatch).theme_color, dux_scene::Color::from_u8(0, 0, 255, 255));
    assert_eq!(Mount::<Swatch>::of(&swatch).tree.borrow().as_ref().unwrap().state().index, 8);
    root.destroy();
    engine.shut_down();
}

#[test]
fn changed_roles_only() {
    use dux_engine::model::{Change, Watcher};

    let (engine, _, model) = scene(&Offscreen::default(), "import Test.Native\nEntryModel {}");
    let rows = model.state::<Rows<Entry>>().unwrap();
    let one = || Entry { uid: 1, label: "one".into() };
    let two = |label: &str| Entry { uid: 2, label: label.into() };
    rows.replace(vec![one(), two("two")]).unwrap();
    let all = Rc::new(RefCell::new(Vec::new()));
    let changes = all.clone();
    let watch: Watcher = Rc::new(move |change| changes.borrow_mut().push(change.clone()));
    let reader = model.as_model().unwrap();
    reader.watch(&watch);
    rows.replace(vec![two("second"), one()]).unwrap();
    rows.replace(vec![two("second"), one()]).unwrap();
    assert!(rows.replace(vec![one(), one()]).is_err());
    let label = Atom::new("label");
    assert_eq!(reader.data(0, label).text().as_ref(), "second");
    assert_eq!(
        &*all.borrow(),
        &[Change::Move { from: 1, to: 0, count: 1 }, Change::Data { at: 0, count: 1, roles: vec![label] },]
    );
    model.destroy();
    engine.shut_down();
}

#[test]
fn one_wake_per_burst_and_no_delivery_after_shutdown() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let engine = Engine::new(Document(""));
    let wakes = Arc::new(AtomicUsize::default());
    let sent = wakes.clone();
    engine.set_waker(Arc::new(move || {
        sent.fetch_add(1, Ordering::Relaxed);
    }));
    let seen = Rc::new(Cell::new(0));
    let value = seen.clone();
    let tx = subscribe(&engine, move |_, n| value.set(n));
    let tx = std::thread::spawn(move || {
        assert!(tx.publish(1));
        assert!(tx.publish(2));
        tx
    })
    .join()
    .unwrap();
    assert_eq!(seen.get(), 0);
    assert_eq!(wakes.load(Ordering::Relaxed), 1);
    engine.poll();
    assert_eq!(seen.get(), 2);
    engine.shut_down();
    assert!(!tx.publish(3));
}

#[derive(QmlObject)]
#[qml(singleton)]
struct Preferences {
    scale_factor: f64,
}

#[test]
fn shared_preferences() {
    let (engine, _, root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Item {
            property var prefs: Preferences
            width: Preferences.scaleFactor * 10
            Component.onCompleted: Preferences.scaleFactor = 1.5
        }
    "#,
    );
    assert_eq!(root.get_named("width").unwrap().number(), 15.);
    let prefs = root.get_named("prefs").unwrap().as_object().unwrap();
    assert_eq!(Preferences::from_qml(&prefs).scale_factor, 1.5);
    root.destroy();
    engine.shut_down();
}

#[derive(QmlView)]
#[qml(snapshot)]
struct Symbol {}

impl Symbol {
    fn render(&self, _: &mut Cx<Self>) -> El {
        static MARK: rune::Icon =
            rune::Icon { name: "test-diamond", view: 24., body: r#"<path d="M12 0L24 12L12 24L0 12Z"/>"# };
        row().items_start().child(rune::icon(&MARK, 24.).color(Color::WHITE))
    }
}

#[test]
fn monochrome_icon() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 60; height: 32; color: "black"
            Symbol {}
        }
    "#,
    );
    let frame = scene.frame(Instant::now()).unwrap();
    let p = off.render(&frame, 1.).unwrap();
    assert!(pixel(&p, 12, 12)[0] > 240);
    assert_eq!(pixel(&p, 1, 1)[0], 0);
    root.destroy();
    engine.shut_down();
}

class! {
    HOST "HostView": ITEM, mod hosted {
        state: |_| Mount::<HostView>::create();
    }
}

struct HostView {
    embedded: QmlElement,
    hits: usize,
}

impl View for HostView {
    fn new(item: &Obj) -> Self {
        let embedded =
            Mount::<Self>::component(item, "tile", "qrc:/Tile.qml", &[("count", Value::Number(7.))]).unwrap();
        Self { embedded, hits: 0 }
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        let cover = el()
            .key("cover")
            .absolute(14., 0.)
            .size(6., 20.)
            .fill(Color::WHITE)
            .hit()
            .on_press(|s: &mut Self| s.hits += 1);
        row().items_start().fill(Color::BLACK).child(el().size(8., 20.)).child(self.embedded.element()).child(cover)
    }
}

#[test]
fn qml_between_rune_draws() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 60; height: 32
            Item { activeFocusOnTab: true }
            HostView { x: 2; y: 2; width: 56; height: 28 }
            Item { activeFocusOnTab: true }
        }
    "#,
    );
    let children = item::children(&root);
    let host = &children[1];
    let mount = Mount::<HostView>::of(host);
    let tile = mount.tree.borrow().as_ref().unwrap().state().embedded.object().clone();
    scene.set_active(true);
    scene.set_scale(1.5);
    let first = scene.frame(Instant::now()).unwrap();
    let p = off.render(&first, 1.5).unwrap();
    assert_eq!(tile.get_named("count").unwrap().number(), 7.);
    assert_eq!(item::local_rect(&tile).w, 24.);
    assert_eq!(pixel(&p, 12, 10), [0, 0, 0, 255]);
    assert_eq!(pixel(&p, 18, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&p, 27, 10), [255, 255, 255, 255]);
    assert_eq!(pixel(&p, 47, 10), [255, 0, 0, 255]);
    for (x, time_ms) in [(18., 3), (12., 500)] {
        assert!(click(&scene, Point::new(x, 8.), time_ms));
    }
    assert_eq!(mount.tree.borrow().as_ref().unwrap().state().hits, 1);
    assert_eq!(tile.get_named("count").unwrap().number(), 8.);
    let next = scene.frame(Instant::now()).unwrap();
    let p = off.render(&next, 1.5).unwrap();
    assert_eq!(pixel(&p, 18, 10), [0, 0, 255, 255]);
    assert_eq!(item::local_rect(&tile).w, 30.);
    focus::force(&children[0], focus::OTHER);
    assert!(scene.input(&tab(false)));
    assert_eq!(scene.focus_item().as_ref(), Some(&tile));
    assert!(scene.input(&tab(false)));
    assert_eq!(scene.focus_item().as_ref(), Some(&children[2]));
    assert!(scene.input(&tab(true)));
    assert_eq!(scene.focus_item().as_ref(), Some(&tile));
    assert!(scene.input(&tab(true)));
    assert_eq!(scene.focus_item().as_ref(), Some(&children[0]));
    scene.frame(Instant::now());
    assert!(scene.frame(Instant::now()).is_none());
    root.destroy();
    assert!(tile.is_ending());
    engine.shut_down();
}

#[derive(QmlView)]
#[qml(snapshot_button, signal fn picked())]
struct Chip {
    #[qml(events)]
    events: Events,
}

impl Chip {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let button = row()
            .key("chip")
            .size(30., 20.)
            .hit()
            .cursor(rune::Cursor::Pointer)
            .child(rune::text("Label"))
            .on_press(|s: &mut Self| s.picked());
        row().items_start().child(button)
    }
}

#[test]
fn idle_button_rebuilds_for_input() {
    let (engine, scene, root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 60; height: 32
            property int count: 0
            Chip { onPicked: parent.count++ }
        }
    "#,
    );
    scene.set_active(true);
    let chip = item::children(&root)[0].clone();
    let idle = || Mount::<Chip>::of(&chip).tree.borrow().is_none();
    scene.frame(Instant::now()).unwrap();
    assert!(idle());
    let pos = Point::new(8., 10.);
    let modifiers = Modifiers::NONE;
    assert!(scene.input(&InputEvent::PointerMove { pos, modifiers, time_ms: 1 }));
    assert!(!idle());
    assert!(click(&scene, pos, 5));
    assert_eq!(root.get_named("count").unwrap().number(), 1.);
    scene.input(&InputEvent::PointerMove { pos: Point::new(50., 10.), modifiers, time_ms: 15 });
    scene.frame(Instant::now());
    assert!(idle());
    tap(&scene, pos);
    scene.frame(Instant::now());
    assert_eq!(root.get_named("count").unwrap().number(), 2.);
    assert!(idle());
    root.destroy();
    engine.shut_down();
}

#[derive(QmlView)]
struct Themed {
    #[qml(theme)]
    theme: Rc<Theme<Color>>,
}

impl Themed {
    fn render(&self, _: &mut Cx<Self>) -> El {
        row().items_start().child(el().size(self.theme.body.size, 16.).fill(self.theme.tokens))
    }
}

#[test]
fn shared_theme_tracks_reads_and_source_changes() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Item {
            id: root
            width: 60; height: 32
            property bool quiet: false
            property int pixels: 11
            property bool linked: true
            Themed { theme: root }
            Themed { x: 30; theme: root.linked ? root : null }
        }
    "#,
    );
    let views = item::children(&root);
    let theme = |i: usize| Mount::<Themed>::of(&views[i]).tree.borrow().as_ref().unwrap().state().theme.clone();
    let draw = || off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    let first = theme(0);
    assert!(Rc::ptr_eq(&first, &theme(1)));
    assert_eq!(first.icon.variations, "'FILL' 1");
    assert_eq!(first.body.features, "'tnum' 1");
    assert_eq!(first.body.family, rune::Family::intern("Test face"));
    assert_eq!(first.body.weight, 550.);
    assert!(first.body.line_height > 0.);
    assert_eq!(pixel(&draw(), 35, 5), [255; 4]);
    root.set(root.ty().slot(dux_engine::Atom::new("pixels")).unwrap(), 20);
    root.set(root.ty().slot(dux_engine::Atom::new("quiet")).unwrap(), true);
    let image = draw();
    assert_eq!(pixel(&image, 46, 5), [0, 0, 0, 255]);
    assert_eq!(item::local_rect(&views[1]).w, 20.);
    assert!(Rc::ptr_eq(&theme(0), &theme(1)));
    assert!(!Rc::ptr_eq(&first, &theme(0)));
    assert!(Mount::<Themed>::of(&views[0]).tree.borrow().as_ref().unwrap().core().reduced_motion());
    root.set(root.ty().slot(dux_engine::Atom::new("linked")).unwrap(), false);
    draw();
    assert!(!Rc::ptr_eq(&theme(0), &theme(1)));
    assert_eq!(item::local_rect(&views[1]).w, 13.);
    engine.shut_down();
}

#[test]
fn window_accessibility_routes_each_tree() {
    use dux_quick::access::{act, ask, role};
    use dux_scene::AccessAction;

    let (engine, scene, root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 60; height: 32
            Accessible.role: Accessible.Grouping
            property int count: 0
            Field { x: 4; width: 40; height: 14 }
            Field { y: 16; width: 40; height: 14 }
            Chip { x: 44; width: 16; height: 24; onPicked: parent.count++ }
        }
    "#,
    );
    scene.set_scale(1.5);
    scene.set_active(true);
    scene.frame(Instant::now());
    let children = item::children(&root);
    let first = ask(&scene);
    let mut seen = std::collections::HashSet::new();
    for n in &first.nodes {
        assert!(n.parent.is_none_or(|id| seen.contains(&id)));
        assert!(seen.insert(n.id));
    }
    assert!(Mount::<Chip>::of(&children[2]).tree.borrow().is_none());
    let buttons: Vec<_> = first.nodes.iter().filter(|n| n.role == role::BUTTON).collect();
    assert_eq!(buttons.len(), 3, "{first:#?}");
    assert_eq!(buttons[0].rect.x, 4.);
    assert_eq!(buttons[0].rect.w, 14.);
    assert_eq!(buttons[1].rect.y, 16.);
    let field = |i: usize| Mount::<Field>::of(&children[i]).tree.borrow();
    act(&scene, buttons[1].id, &AccessAction::Press);
    assert_eq!(field(0).as_ref().unwrap().state().presses, 0);
    assert_eq!(field(1).as_ref().unwrap().state().presses, 1);
    act(&scene, buttons[2].id, &AccessAction::Press);
    assert_eq!(root.get_named("count").unwrap().number(), 1.);
    let editor = first.nodes.iter().find(|n| n.role == role::EDITABLE_TEXT).unwrap().id;
    act(&scene, editor, &AccessAction::Focus);
    scene.frame(Instant::now());
    assert_eq!(scene.focus_item().as_ref(), Some(&children[0]));
    assert_eq!(ask(&scene).focus, Some(editor));
    act(&scene, editor, &AccessAction::SetValue("aéz".into()));
    act(&scene, editor, &AccessAction::Select(1, 3));
    scene.frame(Instant::now());
    let tree = ask(&scene);
    let node = tree.nodes.iter().find(|n| n.id == editor).unwrap();
    assert_eq!(node.value, "aéz");
    assert_eq!(node.text_selection, Some((1, 3)));
    children[1].set(item::item::VISIBLE, false);
    assert!(ask(&scene).nodes.iter().all(|n| n.id != buttons[1].id));
    act(&scene, buttons[1].id, &AccessAction::Press);
    assert_eq!(field(1).as_ref().unwrap().state().presses, 1);
    engine.shut_down();
}

#[derive(QmlView)]
struct Captions {}

impl Captions {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let item = |role| row().size(24., 16.).role(role).focusable(true).hit().on_press(|_: &mut Self| {});
        let button = || item("button");
        row()
            .child(button().key("week").child(rune::text("Week")))
            .child(
                button()
                    .key("inbox")
                    .child(rune::text("Inbox"))
                    .child(rune::text("3").link(rune::Link::new(0..1, "three")).on_link(|_: &mut Self, _, _| {})),
            )
            .child(item("tab").key("day").child(rune::text("Day")))
            .child(rune::text("Week"))
    }
}

#[test]
fn a_button_does_not_repeat_its_label_to_assistive_technology() {
    use dux_quick::access::{ask, role};

    let (engine, scene, _root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Captions { width: 60; height: 32 }
    "#,
    );
    scene.frame(Instant::now());
    let tree = ask(&scene);
    let button = |id: &str| tree.nodes.iter().find(|n| n.identifier == id).unwrap();
    let texts: Vec<_> = tree.nodes.iter().filter(|n| n.role == role::STATIC_TEXT).collect();
    let within = |parent: u64| texts.iter().filter(|n| n.parent == Some(parent)).map(|n| &*n.value).collect::<Vec<_>>();
    assert_eq!(button("week").name, "Week");
    assert!(within(button("week").id).is_empty());
    assert_eq!(button("inbox").name, "Inbox 3");
    assert_eq!(within(button("inbox").id), ["3"]);
    assert!(tree.nodes.iter().any(|n| n.role == role::LINK));
    assert_eq!(button("day").name, "Day");
    assert!(within(button("day").id).is_empty());
    assert_eq!(texts.len(), 2);
    engine.shut_down();
}

#[derive(QmlView)]
struct Outline {}

impl Outline {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let branch = el().key("branch").size(20., 8.).role("treeitem");
        rune::col().child(rune::text("Today").role("heading")).child(el().key("tree").role("tree").child(branch))
    }
}

#[test]
fn headings_and_trees_keep_their_role() {
    let (engine, scene, _root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Outline { width: 60; height: 32 }
    "#,
    );
    scene.frame(Instant::now());
    let tree = dux_quick::access::ask(&scene);
    let named = |role: u32| tree.nodes.iter().find(|n| n.role == role).map(|n| &*n.name);
    assert_eq!(named(0x414), Some("Today"));
    assert!(named(0x23).is_some() && named(0x24).is_some());
    engine.shut_down();
}

const TWO_FIELDS: &str = r#"
    import QtQuick
    import Test.Native
    Item {
        width: 60; height: 32
        Field { focus: true; activeFocusOnTab: true; width: 60; height: 14 }
        Field { objectName: "other"; y: 16; activeFocusOnTab: true; width: 60; height: 14 }
    }
"#;

fn inner_focus(o: &Obj) -> Option<String> {
    let tree = Mount::<Field>::of(o).tree.borrow();
    let runtime = tree.as_ref()?.core();
    let at = runtime.focused_index()?;
    let ring = if runtime.focus_ring_visible(at) { " ring" } else { "" };
    Some(format!("{}{ring}", runtime.tree.node(at).path.rsplit('/').next()?))
}

#[test]
fn a_piece_keeps_its_focus_while_the_window_is_away() {
    let (engine, scene, root) = scene(&Offscreen::default(), TWO_FIELDS);
    let [first, second] = &item::children(&root)[..] else { unreachable!() };
    scene.set_active(true);
    scene.frame(Instant::now());
    scene.input(&tab(false));
    assert_eq!(inner_focus(first).as_deref(), Some("button ring"));
    scene.set_active(false);
    engine.poll_events();
    scene.frame(Instant::now());
    assert_eq!(inner_focus(first), None);
    scene.set_active(true);
    scene.frame(Instant::now());
    assert_eq!(inner_focus(first).as_deref(), Some("button ring"));
    scene.input(&tab(false));
    scene.input(&tab(false));
    assert_eq!((inner_focus(first), inner_focus(second).as_deref()), (None, Some("button ring")));
    scene.input(&tab(true));
    assert_eq!(inner_focus(first).as_deref(), Some("text ring"));
    engine.shut_down();
}

#[test]
fn tab_goes_round_in_a_window_with_one_piece() {
    let (engine, scene, field) = scene(
        &Offscreen::default(),
        "import Test.Native; Field { focus: true; activeFocusOnTab: true; width: 60; height: 32 }",
    );
    scene.set_active(true);
    scene.frame(Instant::now());
    let stops = |back| {
        scene.input(&tab(back));
        inner_focus(&field).unwrap_or_default()
    };
    assert_eq!([(); 3].map(|()| stops(false)), ["button ring", "text ring", "button ring"]);
    assert_eq!([(); 2].map(|()| stops(true)), ["text ring", "button ring"]);
    engine.shut_down();
}

#[test]
fn tab_stops_at_fields_only_where_the_system_says_so() {
    let (engine, scene, root) = scene(&Offscreen::default(), TWO_FIELDS);
    let platform = dux_quick::host::platform(&engine).unwrap();
    let desktop = platform.as_any().downcast_ref::<Desktop>().unwrap();
    desktop.hints.set(dux_scene::StyleHints { tab_to_all: Some(false), ..Default::default() });
    let [first, second] = &item::children(&root)[..] else { unreachable!() };
    scene.set_active(true);
    scene.frame(Instant::now());
    scene.input(&tab(false));
    assert_eq!((inner_focus(first).as_deref(), inner_focus(second)), (Some("text ring"), None));
    scene.input(&tab(false));
    assert_eq!((inner_focus(first), inner_focus(second).as_deref()), (None, Some("text ring")));
    engine.shut_down();
}

#[test]
fn focus_editor_on_open() {
    let (engine, scene, field) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Field { width: 60; height: 32 }
    "#,
    );
    scene.set_active(true);
    focus::force(&field, focus::OTHER);
    assert!(Mount::<Field>::update(&field, |s, tx| {
        s.edit = rune::edit::TextEdit::new("go");
        s.edit.set_selection(0, 2);
        tx.focus_when_shown("text", false);
    }));
    scene.frame(Instant::now());
    assert_eq!(scene.ime().unwrap().text, "go");
    assert!(scene.input(&InputEvent::Ime(ImeEvent::Commit("走".into()))));
    assert_eq!(scene.ime().unwrap().text, "走");
    field.destroy();
    engine.shut_down();
}

#[test]
fn the_focus_of_the_scene_follows_a_view_that_asks_for_it() {
    let (engine, scene, root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 60; height: 32
            property alias field: field
            property alias other: other
            Field { id: field; anchors.fill: parent }
            Item { id: other }
        }
    "#,
    );
    let (field, other) = (item_named(&root, "field"), item_named(&root, "other"));
    for is_active in [true, false] {
        scene.set_active(true);
        focus::force(&other, focus::OTHER);
        scene.frame(Instant::now());
        scene.set_active(is_active);
        assert!(Mount::<Field>::update(&field, |_, tx| tx.focus("text", true)));
        scene.frame(Instant::now());
        scene.set_active(true);
        scene.frame(Instant::now());
        assert_eq!((scene.focus_item().as_ref(), inner_focus(&field).as_deref()), (Some(&field), Some("text ring")));
        focus::force(&other, focus::OTHER);
        scene.frame(Instant::now());
        assert_eq!((scene.focus_item().as_ref(), inner_focus(&field)), (Some(&other), None));
    }
    root.destroy();
    engine.shut_down();
}

#[derive(QmlView)]
struct Results {
    count: i32,
}

impl Results {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let rows = rune::col().w_full().instant_changes().growth(rune::GrowthSpec::default()).virtual_rows(
            self.count.max(0) as usize,
            12.,
            |_: &Self, index| index.to_string().into(),
            |_: &Self, index| {
                let fill = if index == 0 { Color::WHITE } else { Color::BLACK };
                el().w_full().h(12.).instant_changes().fill(fill)
            },
        );
        rune::col().key("list").w_full().h_full().scroll(rune::ScrollSpec { stick_bottom: false }).child(rows)
    }
}

#[test]
fn virtual_rows_follow_the_model() {
    let off = Offscreen::default();
    let (engine, scene, root) = scene(
        &off,
        r#"
        import QtQuick
        import Test.Native
        Rectangle {
            width: 60; height: 32; color: "red"
            Results { width: 50; height: 20; count: 1000 }
        }
    "#,
    );
    let render = || off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    let p = render();
    assert_eq!(pixel(&p, 5, 6), [255, 255, 255, 255]);
    assert_eq!(pixel(&p, 5, 16), [0, 0, 0, 255]);
    assert_eq!(pixel(&p, 5, 24), [255, 0, 0, 255]);
    let list = item::children(&root)[0].clone();
    list.set(list.ty().slot(dux_engine::Atom::new("count")).unwrap(), 1);
    let p = render();
    assert_eq!(pixel(&p, 5, 16), [255, 0, 0, 255]);
    root.destroy();
    engine.shut_down();
}

#[test]
fn every_weight_is_as_wide_as_in_quick() {
    let off = Offscreen::default();
    let text = off.text();
    let fonts = font_dir();
    let add = |name: &str| text.add_font_file(&fonts.join("google-sans-flex").join(name)).unwrap();
    add("GoogleSansFlex-500.ttf");
    let (engine, scene, root) = scene(&off, "import Test.Native\nField { width: 40; height: 14 }");
    scene.frame(Instant::now());
    add("GoogleSansFlex-600.ttf");
    add("GoogleSansFlex.ttf");
    add("GoogleSansFlex-700.ttf");
    let value = "A title that goes on for so long that it needs";
    for (weight, pixel_size) in [(400, 12.), (400, 16.), (500, 12.), (500, 16.), (600, 14.), (700, 12.)] {
        let font = FontSpec { families: vec!["Google Sans Flex".into()], pixel_size, weight, ..Default::default() };
        let quick = text.layout(&dux_scene::TextRequest::new(value, font.clone())).natural_width();
        let native = f64::from(rune::text::measure(value, &[], text_style(&*text, &font), None).0);
        assert!((native / quick - 1.).abs() < 0.01, "{weight} {pixel_size}: {quick} {native}");
    }
    root.destroy();
    engine.shut_down();
}
