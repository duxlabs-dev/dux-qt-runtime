use super::*;

thread_local!(static ALIVE: Cell<usize> = const { Cell::new(0) });

struct Counted;

impl Default for Counted {
    fn default() -> Self {
        ALIVE.set(ALIVE.get() + 1);
        Self
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        ALIVE.set(ALIVE.get() - 1);
    }
}

#[derive(QmlView)]
#[qml(instant)]
struct Memo {
    #[qml(theme)]
    theme: Rc<Theme<Color>>,
    text: String,
    #[qml(local)]
    edit: rune::edit::TextEdit,
    #[qml(local)]
    _alive: Counted,
}

impl Memo {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let field = rune::text_input(&self.edit, self.theme.body)
            .key("text")
            .label("Memo")
            .single_line()
            .w(40.)
            .on_edit(|s: &mut Self| &mut s.edit);
        let mark = el().size(4., 4.).fill(self.theme.tokens);
        row().items_start().child(rune::col().items_start().child(field).child(mark))
    }
}

pub(super) fn register(engine: &Engine) {
    Memo::register(engine, "Test.Native");
}

fn preedit(text: &str) -> InputEvent {
    InputEvent::Ime(ImeEvent::Preedit { text: text.into(), caret: Some(text.len()) })
}

#[test]
fn an_input_method_goes_from_a_qml_field_to_a_native_one_and_back() {
    let (engine, scene, root) = scene(
        &Offscreen::default(),
        r#"
        import QtQuick
        import Test.Native
        Item {
            width: 60; height: 32
            property alias quick: quick
            property alias native: native
            TextInput { id: quick; width: 20; height: 24 }
            Field { id: native; x: 20; width: 40; height: 24 }
        }
    "#,
    );
    let (quick, native) = (item_named(&root, "quick"), item_named(&root, "native"));
    let type_in = |field: &Obj, composed: &str, text: &str| {
        focus::force(field, focus::OTHER);
        if field == &native {
            Mount::<Field>::update(field, |_, tx| tx.focus("text", false));
        }
        scene.frame(Instant::now());
        assert!(!scene.ime().unwrap().composing);
        assert!(scene.input(&preedit(composed)));
        assert!(scene.ime().unwrap().composing);
        assert!(scene.input(&InputEvent::Ime(ImeEvent::Commit(text.into()))));
        scene.frame(Instant::now());
        scene.ime().unwrap()
    };
    scene.set_active(true);
    let quick_text = || quick.get_named("text").unwrap().text().to_string();
    let native_text = || Mount::<Field>::of(&native).tree.borrow().as_ref().unwrap().state().edit.text.to_string();
    assert_eq!(type_in(&quick, "か", "火").text, "火");
    let ime = type_in(&native, "みず", "水");
    assert_eq!(ime.text, "水");
    assert!(ime.caret.x >= 34., "{:?}", ime.caret);
    assert_eq!(type_in(&quick, "き", "木").text, "火木");
    assert_eq!((quick_text(), native_text()), ("火木".into(), "水".into()));

    assert!(scene.input(&preedit("ひ")));
    focus::force(&native, focus::OTHER);
    scene.frame(Instant::now());
    assert!(!scene.ime().unwrap().composing);
    assert_eq!((quick_text(), native_text()), ("火木ひ".into(), "水".into()));
    assert!(scene.input(&preedit("つき")));
    focus::force(&quick, focus::OTHER);
    scene.frame(Instant::now());
    assert!(!scene.ime().unwrap().composing);
    assert_eq!((quick_text(), native_text()), ("火木ひ".into(), "水つき".into()));
    root.destroy();
    engine.shut_down();
}

#[test]
fn a_new_theme_and_font_size_keep_what_is_typed() {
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
            property alias memo: memo
            Memo { id: memo; theme: root }
        }
    "#,
    );
    let memo = item_named(&root, "memo");
    let draw = || off.render(&scene.frame(Instant::now()).unwrap(), 1.).unwrap();
    scene.set_active(true);
    focus::force(&memo, focus::OTHER);
    Mount::<Memo>::update(&memo, |_, tx| tx.focus("text", false));
    draw();
    assert!(scene.input(&InputEvent::Ime(ImeEvent::Commit("words".into()))));
    let before = draw();
    let height = item::local_rect(&memo).h;
    assert_eq!(pixel(&before, 2, height as u32 - 2), [255; 4]);
    root.set(root.ty().slot(dux_engine::Atom::new("pixels")).unwrap(), 16);
    root.set(root.ty().slot(dux_engine::Atom::new("quiet")).unwrap(), true);
    let after = draw();
    let taller = item::local_rect(&memo).h;
    assert!(taller > height + 3., "{height} {taller}");
    assert_eq!(pixel(&after, 2, taller as u32 - 2), [0, 0, 0, 255]);
    assert_eq!(scene.ime().unwrap().text, "words");
    assert!(Mount::<Memo>::of(&memo).read(|rt| rt.has_focus()));
    root.destroy();
    engine.shut_down();
}

#[test]
fn a_reload_frees_the_old_pieces_and_keeps_what_qml_stores() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("main.qml");
    let source = r#"import QtQuick
        import Quickshell
        import Test.Native
        Item {
            id: root
            width: 60; height: 32
            property bool quiet: false
            property int pixels: 11
            PersistentProperties { id: store; reloadableId: "memo"; property string text }
            Memo { theme: root; text: store.text }
            function keep() { store.text = "kept" }
        }
    "#;
    std::fs::write(&file, source).unwrap();
    let text = Offscreen::default().text();
    let app = crate::App::new().register(move |e| {
        e.provide(Rc::new(Host::new(Desktop::with_renderer(text.clone(), 1., GraphicsApi::Unknown))));
        dux_shell::register(e);
        register(e);
        register_theme(e, |_, _| Theme::<Color>::default());
    });
    let memo_of = |root: &Obj| item::children(root)[0].clone();
    let load = |old: Option<&Obj>| {
        let (engine, root) = services::open(&app, &file).unwrap();
        dux_shell::reload(&root, old);
        let scene = Scene::new(&engine);
        scene.set_size(Size::new(60., 32.));
        scene.set_visibility(2);
        item::set_parent_item(&root, Some(scene.content()));
        scene.frame(Instant::now());
        (engine, scene, root)
    };
    let mut now = load(None);
    now.0.invoke(&now.2, "keep", &[]).unwrap().unwrap();
    let mut gone = Vec::new();
    for _ in 0..20 {
        let next = load(Some(&now.2));
        let (engine, scene, root) = std::mem::replace(&mut now, next);
        gone.push((root.downgrade(), memo_of(&root).downgrade()));
        root.destroy();
        engine.shut_down();
        drop((engine, scene, root));
        dux_shell::post_reload(&now.0);
        assert_eq!(memo_of(&now.2).get_named("text").unwrap().text().to_string(), "kept");
        assert_eq!(ALIVE.get(), 1);
    }
    assert!(gone.iter().all(|(root, memo)| root.upgrade().is_none() && memo.upgrade().is_none()));
    now.2.destroy();
    now.0.shut_down();
    assert_eq!(ALIVE.get(), 0);
}
