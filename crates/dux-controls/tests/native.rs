//! Boundary tests for the native APIs used by layouts and controls.
use dux_controls::{
    buttons::{b, press, release},
    combo::cb,
    scroll::bar,
};
use dux_engine::{
    Atom, Engine, Error, Member, Native, Obj, Source, Value, class,
    model::{Change, Model, Watcher, Watchers},
};
use dux_qml::unit::Unit;
use dux_quick::{
    clock,
    image::{ImageData, ImageProvider, ImageReply, add_image_provider, image_base},
    item::{self, item as i},
};
use dux_scene::{Pixels, Size};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

struct Case(&'static str);
impl Source for Case {
    fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
        assert_eq!(url, "file:///Case.qml");
        Ok(Arc::new(dux_qml::compile(url, self.0).unwrap()))
    }
}
fn engine(qml: &'static str) -> Engine {
    let e = Engine::new(Case(qml));
    dux_quick::register(&e);
    dux_controls::register(&e);
    e.on_warning(|e| panic!("{e}"));
    e
}
fn make(e: &Engine) -> Obj {
    e.create("file:///Case.qml").unwrap()
}
#[test]
fn pre_draw_polish() {
    let e = engine(
        "import QtQuick\nimport QtQuick.Layouts\nRowLayout {spacing:3; Item {implicitWidth:10;implicitHeight:8} Item {implicitWidth:6;implicitHeight:5}}",
    );
    let row = make(&e);
    let parts = item::children(&row);
    dux_quick::polish::ensure(&row);
    item::tree(&row);
    for n in 11..=18 {
        parts[0].set(i::IMPLICIT_WIDTH, n)
    }
    dux_quick::polish::ensure(&row);
    item::tree(&row);
    assert_eq!(row.num(i::IMPLICIT_WIDTH), 27.);
    assert_eq!(parts[1].num(i::X), 21.);
    parts[0].set(i::VISIBLE, false);
    dux_quick::polish::ensure(&row);
    item::tree(&row);
    assert_eq!(parts[1].num(i::X), 0.);
    row.destroy();
    e.shut_down()
}
#[test]
fn pressed_signal_and_property() {
    let e = engine("import QtQuick.Controls\nButton { property bool seen: false;onPressed: seen=pressed }");
    let o = make(&e);
    press(&o, 8., 9.);
    assert!(o.flag(b::PRESSED) && o.flag(b::DOWN));
    assert!(o.get_named("seen").unwrap().same(&true.into()));
    release(&o, false);
    assert!(!o.flag(b::PRESSED));
    o.destroy();
    e.shut_down()
}
#[test]
fn normalized_scroll_position() {
    let e = engine(
        r#"import QtQuick
 import QtQuick.Controls
 Item {
    width:100; height:80
    property real contentHeight:320
    property real contentY:0
    property alias bar: scrollbar
    ScrollBar.vertical: ScrollBar {id:scrollbar}
 }"#,
    );
    let area = make(&e);
    let bar = area.get_named("bar").unwrap().as_object().unwrap();
    assert_eq!(bar.num(bar::SIZE), 0.25);
    let offset = area.ty().slot(Atom::new("contentY")).unwrap();
    area.set(offset, 80.);
    assert_eq!(bar.num(bar::POSITION), 0.25);
    bar.set(bar::POSITION, 0.5);
    assert_eq!(area.num(offset), 160.);
    area.destroy();
    e.shut_down()
}
class! {ROWS "Rows":dux_engine::builtin::QT_OBJECT,mod rows{
 state: |_|Rc::new(Rows::default());
}}
#[derive(Default)]
struct Rows {
    delta: Cell<i32>,
    watchers: Watchers,
}
impl Native for Rows {
    fn as_model(&self) -> Option<&dyn Model> {
        Some(self)
    }
}
impl Model for Rows {
    fn count(&self) -> usize {
        2
    }
    fn roles(&self) -> Vec<Atom> {
        vec![Atom::new("name"), Atom::new("code")]
    }
    fn data(&self, row: usize, role: Atom) -> Value {
        if role == Atom::new("name") { ["Paris", "Oslo"][row].into() } else { ([3, 7][row] + self.delta.get()).into() }
    }
    fn watch(&self, w: &Watcher) {
        self.watchers.add(w)
    }
}
#[test]
fn role_updates() {
    let e = engine(
        r#"import QtQuick.Controls
 ComboBox {textRole:"name"; valueRole:"code"}"#,
    );
    let rows = Obj::of(&e, &ROWS);
    let o = make(&e);
    o.set(cb::MODEL, rows.clone());
    assert_eq!(&*o.string(cb::CURRENT_TEXT), "Paris");
    assert_eq!(o.num(cb::CURRENT_VALUE), 3.);
    o.set(cb::CURRENT, 1);
    assert_eq!(&*o.string(cb::CURRENT_TEXT), "Oslo");
    assert_eq!(o.num(cb::CURRENT_VALUE), 7.);
    let state = rows.state::<Rows>().unwrap();
    state.delta.set(4);
    state.watchers.tell(&Change::Data { at: 1, count: 1, roles: vec![Atom::new("code")] });
    assert_eq!(o.num(cb::CURRENT_VALUE), 11.);
    o.destroy();
    rows.destroy();
    e.shut_down()
}
#[test]
fn shipped_documents_compile() {
    for (name, source) in [
        ("TextField", include_str!("../qml/TextField.qml")),
        ("TextArea", include_str!("../qml/TextArea.qml")),
        ("Fusion/TextField", include_str!("../qml/Fusion/TextField.qml")),
        ("Fusion/TextArea", include_str!("../qml/Fusion/TextArea.qml")),
        ("Material/TextField", include_str!("../qml/Material/TextField.qml")),
        ("Material/TextArea", include_str!("../qml/Material/TextArea.qml")),
        ("Label", include_str!("../qml/Label.qml")),
        ("BasicLabel", include_str!("../qml/BasicLabel.qml")),
        ("BasicTextField", include_str!("../qml/BasicTextField.qml")),
        ("BasicTextArea", include_str!("../qml/BasicTextArea.qml")),
        ("BusyIndicator", include_str!("../qml/BusyIndicator.qml")),
        ("HorizontalHeaderView", include_str!("../qml/HorizontalHeaderView.qml")),
        ("VerticalHeaderView", include_str!("../qml/VerticalHeaderView.qml")),
    ] {
        dux_qml::compile(&format!("qrc:/controls/{name}.qml"), source).unwrap();
    }
}

#[test]
fn engine_style_and_qualified_override() {
    use dux_controls::style::Style;
    for (name, width) in [("Basic", 100.), ("Fusion", 80.), ("Material", 64.)] {
        let e = Engine::new(Case(
            r#"import QtQuick.Controls
import QtQuick.Controls.Basic as B
Button {property var other: B.Button {}}"#,
        ));
        dux_quick::register(&e);
        dux_controls::register_with_style(&e, Style::from_env(Some(name)));
        let o = make(&e);
        assert_eq!(o.num(i::IMPLICIT_WIDTH), width);
        assert_eq!(o.get_named("other").unwrap().as_object().unwrap().num(i::IMPLICIT_WIDTH), 100.);
        o.destroy();
        e.shut_down()
    }
}

#[test]
fn scroll_view_content() {
    use dux_controls::control::{c, pane};
    let e = engine(
        r#"import QtQuick
import QtQuick.Controls.Basic
ScrollView {
    width:100; height:80
    property alias child: child
    Item {id:child;implicitWidth:160;implicitHeight:120}
}"#,
    );
    let o = make(&e);
    let f = o.obj(c::CONTENT).unwrap();
    let k = o.get_named("child").unwrap().as_object().unwrap();
    let width = f.ty().slot(Atom::new("contentWidth")).unwrap();
    let height = f.ty().slot(Atom::new("contentHeight")).unwrap();
    assert!(f.flag(i::CLIP));
    assert_eq!((f.num(i::WIDTH), f.num(i::HEIGHT)), (100., 80.));
    assert_eq!((f.num(width), f.num(height)), (160., 120.));
    assert_eq!(item::parent_item(&k), f.get_named("contentItem").unwrap().as_object());
    assert_eq!((o.num(pane::W), o.num(pane::H)), (160., 120.));
    k.set(i::IMPLICIT_HEIGHT, 40.);
    assert_eq!((f.num(height), o.num(pane::H)), (40., 40.));
    o.destroy();
    e.shut_down()
}

#[test]
fn field_decorations() {
    let e = engine(
        r#"import QtQuick
import QtQuick.Controls.Material
import Dux.Controls.Parts
Text {
    id: control
    property string placeholderText: "Title"
    property string preeditText
    property color placeholderTextColor: "gray"
    Material.containerStyle: Material.Outlined
    font.pixelSize: 16
    FieldHint { field: control }
    MaterialFieldHint { id: prompt; field: control }
    MaterialFieldFrame { id: frame; field: control; gap: prompt.gap }
    property alias background: frame
    property alias floating: prompt.floating
}"#,
    );
    let o = make(&e);
    let frame = o.get_named("background").unwrap().as_object().unwrap();
    assert_eq!(frame.num(i::IMPLICIT_HEIGHT), 56.);
    assert!(!o.get_named("floating").unwrap().truthy());
    o.set(o.ty().slot(Atom::new("text")).unwrap(), "Project");
    assert!(o.get_named("floating").unwrap().truthy());
    o.destroy();
    e.shut_down()
}

#[test]
fn basic_menu_paints_panel_rule_and_check() {
    use dux_scene::{Cmd, DisplayList};
    fn count(l: &DisplayList) -> (usize, usize, usize) {
        let mut n = (0, 0, 0);
        for cmd in &l.cmds {
            match cmd {
                Cmd::Rect(r) if r.border > 0. => n.0 += 1,
                Cmd::Rect(r) if r.rect.h == 1. => n.1 += 1,
                Cmd::Path(_) => n.2 += 1,
                Cmd::List(child) => {
                    let c = count(child);
                    n.0 += c.0;
                    n.1 += c.1;
                    n.2 += c.2;
                }
                _ => {}
            }
        }
        n
    }
    let e = engine(
        "import QtQuick\nimport QtQuick.Controls.Basic\nMenu { width: 240; MenuItem { checkable:true; checked:true } MenuSeparator {} MenuItem {} }",
    );
    let menu = make(&e);
    assert_eq!(count(&item::tree(&menu)).0, 1);
    let entry = menu.get_named("contentItem").unwrap().as_object().unwrap();
    let children = item::children(&dux_quick::flickable::content_item(&entry).unwrap());
    assert_eq!(count(&item::tree(&children[1])).1, 1);
    assert_eq!(count(&item::tree(&children[0])).2, 1);
    children[0].set(b::CHECKED, false);
    assert_eq!(count(&item::tree(&children[0])).2, 0);
    menu.destroy();
    e.shut_down();
}

#[test]
fn basic_observes_system_palette_and_preserves_overrides() {
    use dux_engine::qt_api;
    let e = engine(
        "import QtQuick\nimport QtQuick.Controls.Basic\nMenu { width: 160; height: 100; palette.text: 'red'; property color ink: palette.text; property color paper: palette.base }",
    );
    let menu = make(&e);
    let hints = qt_api::style_hints(&e);
    let paper = || menu.get_named("paper").unwrap().as_color().unwrap();
    let ink = || menu.get_named("ink").unwrap().as_color().unwrap();
    let light = paper();
    let red = ink();
    let before = item::tree(&menu);
    hints.set(qt_api::hints::COLOR_SCHEME, 2);
    assert!(paper().r < 0.3);
    assert_eq!(ink(), red);
    assert!(!Rc::ptr_eq(&before, &item::tree(&menu)));
    hints.set(qt_api::hints::COLOR_SCHEME, 1);
    assert_eq!(paper(), light);
    menu.destroy();
    e.shut_down();
}
#[test]
fn a_field_shows_only_its_own_background() {
    let e = engine(
        "import QtQuick
import QtQuick.Controls.Material
Item {
    TextField { background: Rectangle { objectName: 'own' } }
    Flickable { TextArea.flickable: TextArea { background: Rectangle { objectName: 'own' } } }
}",
    );
    let root = make(&e);
    let mut at = item::children(&root);
    let mut backgrounds = Vec::new();
    while let Some(o) = at.pop() {
        if o.num(i::Z) == -1. {
            backgrounds.push(o.get_named("objectName").unwrap().text().to_string());
        }
        at.extend(item::children(&o));
    }
    assert_eq!(backgrounds, ["own", "own"]);
    root.destroy();
    e.shut_down()
}
#[test]
fn an_item_with_only_a_width_keeps_it_as_its_hint() {
    let e = engine(
        "import QtQuick
import QtQuick.Layouts
RowLayout {
    spacing: 10
    Item { Layout.fillWidth: true; width: parent.width; implicitHeight: 5 }
    Item { width: 40; implicitHeight: 5 }
}",
    );
    let row = make(&e);
    dux_quick::polish::ensure(&row);
    assert_eq!(row.num(i::IMPLICIT_WIDTH), 50.);
    row.set(i::WIDTH, 200.);
    dux_quick::polish::ensure(&row);
    let widths: Vec<_> = item::children(&row).iter().map(|c| c.num(i::WIDTH)).collect();
    assert_eq!((row.num(i::IMPLICIT_WIDTH), widths), (50., vec![150., 40.]));
    row.destroy();
    e.shut_down()
}
#[test]
fn a_page_of_a_stack_is_in_place_and_gets_the_focus() {
    let e = engine(
        "import QtQuick
import QtQuick.Controls.Basic
StackView {
    width: 60; height: 40
    property string log
    onCurrentItemChanged: log += `${currentItem.objectName} ${currentItem.focus};`
    property Component page: Item {
        property string saw
        Component.onCompleted: StackView.view, saw = `${parent !== null} ${width}x${height}`
    }
    function go() {
        const one = push(page, { objectName: 'one' }, StackView.Immediate);
        replace(null, page, { objectName: 'two' }, StackView.Immediate);
        log += `${depth} ${one.saw}`;
    }
}",
    );
    let stack = make(&e);
    _ = e.invoke(&stack, "go", &[]).unwrap();
    assert_eq!(stack.get_named("log").unwrap().text().to_string(), "one true;two true;1 true 60x40");
    stack.destroy();
    e.shut_down()
}
#[test]
fn popups_keep_drops_and_shortcuts_from_what_is_behind() {
    use dux_scene::{DropEvent, InputEvent, KeyEvent, Modifiers, Point, Size};
    let e = engine(
        "import QtQuick
import QtQuick.Controls.Basic
Window {
    id: win
    property string log
    Item {
        anchors.fill: parent
        DropArea { width: 100; height: 100; onDropped: d => { win.log += 'behind;'; d.accept() } }
        Shortcut { sequence: 'm'; onActivated: win.log += 'window;' }
    }
    Popup {
        id: p; y: 50; width: 100; height: 50; padding: 0
        enter: Transition {} exit: Transition {}
        contentItem: Item {
            DropArea { anchors.fill: parent; onDropped: d => { win.log += 'inside;'; d.accept() } }
            Shortcut { sequence: 'p'; onActivated: win.log += 'popup;' }
        }
    }
    function show(modal, policy) { p.close(); p.modal = modal; p.closePolicy = policy; p.open() }
    function hide() { p.close() }
}",
    );
    let win = make(&e);
    let s = dux_quick::window::scene_of(&win).unwrap();
    s.set_size(Size::new(200., 200.));
    s.set_active(true);
    let tried = || {
        for y in [20., 70.] {
            let pos = Point::new(20., y);
            s.input(&InputEvent::Drop(DropEvent::Enter { pos, formats: vec!["text/plain".into()], actions: 1 }));
            s.input(&InputEvent::Drop(DropEvent::Drop { pos, data: Vec::new(), action: 1 }));
        }
        for (key, text) in [(0x4d, "m"), (0x50, "p")] {
            let (text, modifiers) = (text.to_string(), Modifiers::NONE);
            let k = KeyEvent { pressed: true, key, text, modifiers, repeat: false, scan_code: 0, plain: 0, time_ms: 0 };
            s.input(&InputEvent::Key(k));
        }
        let log = win.ty().slot(Atom::new("log")).unwrap();
        let said = win.string(log);
        win.set(log, "");
        said.to_string()
    };
    let show = |modal: bool, policy: i32| {
        e.invoke(&win, "show", &[modal.into(), policy.into()]).unwrap().unwrap();
        tried()
    };
    assert_eq!(show(false, 0), "behind;inside;window;popup;");
    assert_eq!(show(true, 0), "inside;popup;");
    // `Popup.CloseOnEscape`
    assert_eq!(show(false, 16), "behind;inside;popup;");
    e.invoke(&win, "hide", &[]).unwrap().unwrap();
    assert_eq!(tried(), "behind;behind;window;popup;");
    win.destroy();
    e.shut_down()
}

/// A bar that nobody uses isn't drawn, nor is an indicator where all is in sight.
#[test]
fn basic_scroll_bars_paint_only_while_they_show() {
    use dux_scene::{Cmd, DisplayList};
    fn rects(l: &DisplayList) -> usize {
        let of = |cmd: &Cmd| match cmd {
            Cmd::Rect(_) => 1,
            Cmd::List(child) => rects(child),
            _ => 0,
        };
        l.cmds.iter().map(of).sum()
    }
    for (qml, shown) in [
        ("ScrollBar { size: 0.5 }", 0),
        ("ScrollBar { size: 1; active: true }", 0),
        ("ScrollBar { size: 0.5; active: true }", 1),
        ("ScrollBar { size: 1; policy: ScrollBar.AlwaysOn }", 1),
        ("ScrollIndicator { size: 0.5; active: true }", 1),
        ("ScrollIndicator { size: 1; active: true }", 0),
        ("ScrollIndicator { size: 0.5 }", 0),
    ] {
        let source =
            format!("import QtQuick\nimport QtQuick.Controls.Basic\n{}", qml.replace("{", "{ width: 10; height: 90;"));
        let e = engine(source.leak());
        let o = make(&e);
        assert_eq!(rects(&item::tree(&o)), shown, "{qml}");
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn a_busy_bar_rests_while_it_is_hidden() {
    let bar = ("ProgressBar { indeterminate: true }", "indeterminate");
    let ring = ("BusyIndicator {}", "running");
    for (style, (control, on)) in [("Fusion", bar), ("Material", bar), ("Basic", ring)] {
        let source = format!(
            "import QtQuick\nimport QtQuick.Controls.{style}\nWindow {{ visible: true; Item {{ visible: false; {control} }} }}"
        );
        let e = engine(source.leak());
        let o = make(&e);
        let window = o.ty().slot(Atom::new("visible")).unwrap();
        let parent = item::children(dux_quick::window::scene_of(&o).unwrap().content())[0].clone();
        let busy = item::children(&parent)[0].clone();
        let on = busy.ty().slot(Atom::new(on)).unwrap();
        let mut moves = vec![clock::active(&e)];
        for (of, slot, value) in [
            (&parent, i::VISIBLE, true),
            (&parent, i::VISIBLE, false),
            (&parent, i::VISIBLE, true),
            (&busy, i::VISIBLE, false),
            (&busy, i::VISIBLE, true),
            (&o, window, false),
            (&o, window, true),
            (&busy, on, false),
        ] {
            of.set(slot, value);
            moves.push(clock::active(&e));
        }
        assert_eq!(moves, [false, true, false, true, false, true, false, true, false], "{style} {control}");
        o.destroy();
        e.shut_down();

        // Without a window, as when only a ShaderEffectSource shows it.
        let e = engine(format!("import QtQuick\nimport QtQuick.Controls.{style}\n{control}").leak());
        let o = make(&e);
        assert!(clock::active(&e), "{style} {control}");
        o.destroy();
        e.shut_down();
    }
}

/// Also when it gets its size after it was made, and then it goes all the way.
#[test]
fn the_busy_bars_of_fusion_and_material_move() {
    for (style, half, x) in [("Fusion", 650, 90.), ("Material", 600, 97.5)] {
        let source = format!("import QtQuick\nimport QtQuick.Controls.{style}\nProgressBar {{ indeterminate: true }}");
        let e = engine(source.leak());
        // Stops the clock for as long as it is there.
        let (start, _kept) = (Instant::now() + Duration::from_secs(60), clock::subscribe(&e, |_| {}));
        clock::tick(&e, start);
        let o = make(&e);
        o.set(i::WIDTH, 300);
        dux_quick::polish::ensure(&o);
        clock::tick(&e, start + Duration::from_millis(half));
        let bar = item::children(&o.get_named("contentItem").unwrap().as_object().unwrap())[0].clone();
        assert_eq!(bar.num(i::X), x, "{style}");
        o.destroy();
        e.shut_down();
    }
}

/// The groove is a bar's background, and its fill and blocks are its content, each only while a document has none there.
#[test]
fn a_basic_bar_draws_only_the_parts_that_are_its_own() {
    use dux_scene::{Cmd, DisplayList};
    fn rects(l: &DisplayList) -> usize {
        let of = |cmd: &Cmd| match cmd {
            Cmd::Rect(_) => 1,
            Cmd::List(child) => rects(child),
            _ => 0,
        };
        l.cmds.iter().map(of).sum()
    }
    for (own, shown) in [("", 2), ("background: Item {}", 1), ("contentItem: Item {}", 1)] {
        let source =
            format!("import QtQuick\nimport QtQuick.Controls.Basic\nProgressBar {{ width: 200; value: 0.5; {own} }}");
        let e = engine(source.leak());
        let o = make(&e);
        assert_eq!(rects(&item::tree(&o)), shown, "{own}");
        o.destroy();
        e.shut_down();
    }
}

/// The places are those of the blocks in Qt, 946 and 2646 ms after the bar came into sight.
#[test]
fn the_basic_busy_bar_moves_as_in_qt_and_rests_while_nobody_draws_it() {
    use dux_scene::{Cmd, DisplayList};
    fn blocks(list: &DisplayList, at: &mut Vec<f64>) {
        for cmd in &list.cmds {
            match cmd {
                Cmd::Rect(r) if r.rect.w == 16. => at.push(r.rect.x.round()),
                Cmd::Child { list, .. } | Cmd::List(list) => blocks(list, at),
                _ => {}
            }
        }
    }
    let e = engine(
        "import QtQuick\nimport QtQuick.Controls.Basic\nItem { Item { ProgressBar { width: 400; indeterminate: true } } }",
    );
    let o = make(&e);
    let parent = item::children(&o)[0].clone();
    let bar = item::children(&parent)[0].clone();
    // Stops the clock for as long as it is there.
    let (start, kept) = (Instant::now() + Duration::from_secs(60), clock::subscribe(&e, |_| {}));
    clock::tick(&e, start);
    item::tree(&o);
    drop(kept);
    for (ms, places) in [(946, [15., 79., 143., 207.]), (2646, [162., 184., 252., 320.])] {
        clock::tick(&e, start + Duration::from_millis(ms));
        let mut at = Vec::new();
        blocks(&item::tree(&o), &mut at);
        assert!(at.len() == 4 && at.iter().zip(places).all(|(a, b)| (a - b).abs() <= 1.), "{ms}: {at:?}");
    }
    for (hidden, ms) in [(&parent, 2700), (&bar, 2800)] {
        assert!(clock::active(&e));
        hidden.set(i::VISIBLE, false);
        for later in [0, 16, 32] {
            clock::tick(&e, start + Duration::from_millis(ms + later));
            item::tree(&o);
        }
        assert!(!clock::active(&e));
        hidden.set(i::VISIBLE, true);
        item::tree(&o);
    }
    o.destroy();
    e.shut_down();
}

#[test]
fn fusion_field_top_shadow() {
    let e = engine(
        r#"import QtQuick
import QtQuick.Controls.Fusion
Item {
    TextField { width: 140 }
    TextArea { width: 160; enabled: false }
    SearchField { width: 180 }
}"#,
    );
    let root = make(&e);
    dux_quick::polish::flush(&e);
    let fields = item::children(&root);
    assert_eq!(fields.len(), 3);
    for field in fields {
        let bg = field.get_named("background").unwrap().as_object().unwrap();
        let shadow = item::children(&bg).into_iter().find(|line| line.num(i::Y) == 1.).expect("top shadow");
        assert_eq!((shadow.num(i::X), shadow.num(i::HEIGHT)), (2., 1.));
        assert_eq!(shadow.num(i::WIDTH), field.num(i::WIDTH) - 4.);
        let ink = shadow.get_named("color").unwrap().as_color().unwrap();
        assert_eq!((ink.r, ink.g, ink.b, ink.a), (0., 0., 0., 18. / 255.));
    }
    root.destroy();
    e.shut_down()
}

#[test]
fn icon_binding_copies_fields_and_tracks_changes() {
    let e = engine(
        r#"
        import QtQuick
        import QtQuick.Controls.impl
        import QtQuick.Templates as T
        T.Button {
            id: root
            icon.width: 17
            IconLabel { id: label; icon: root.icon }
            property int measured: label.icon.width
            property var copy: label.icon
        }
    "#,
    );
    let button = make(&e);
    let source = button.group(b::ICON).unwrap();
    let Value::Object(copy) = button.get_named("copy").unwrap() else { panic!() };
    assert!(source != copy);
    assert!(button.get_named("measured").unwrap().same(&17.into()));
    source.set(dux_controls::buttons::icon::W, 29);
    assert!(button.get_named("measured").unwrap().same(&29.into()));
    button.destroy();
    e.shut_down()
}

#[test]
fn fluent_field_overrides_the_implicit_style() {
    let e = engine("import QtQuick.Controls.FluentWinUI3\nimport QtQuick.Controls\nTextField { text: 'abc' }");
    let field = make(&e);
    let metric = |name| field.get_named(name).unwrap().number();
    assert_eq!((metric("implicitWidth"), metric("implicitHeight")), (160., 30.));
    assert_eq!((metric("leftPadding"), metric("topPadding")), (12., 5.));
}

#[test]
fn explicit_types_precede_the_implicit_controls_style() {
    // Qt 6.12.1 resolves the indirect style after direct imports, in either order.
    for (imports, expected) in [
        ("import Local\nimport QtQuick.Controls\nButtonGroup {}", true),
        ("import QtQuick.Controls\nimport Local\nButtonGroup {}", true),
        ("import Local\nimport QtQuick.Controls.Basic\nButtonGroup {}", false),
        ("import Local\nimport QtQuick.Templates\nButtonGroup {}", false),
    ] {
        let e = engine(imports);
        e.register_embedded(
            "Local",
            "ButtonGroup",
            "qrc:/Local/ButtonGroup.qml",
            "import QtQml\nQtObject { property bool local: true }",
        );
        let obj = make(&e);
        assert_eq!(obj.get_named("local").is_some(), expected, "{imports}");
        obj.destroy();
        e.shut_down();
    }
}

struct Folder;
impl ImageProvider for Folder {
    fn request(&self, _: &str, _: Size, _: f64, done: ImageReply) {
        done(Ok(ImageData::Pixels(Pixels { width: 8, height: 4, rgba: vec![255; 128].into() })))
    }
}
fn until(e: &Engine, ready: impl Fn() -> bool) {
    for _ in 0..30_000 {
        e.poll();
        if ready() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("no picture")
}

#[test]
fn icons_by_name_show_the_theme_picture() {
    let e = engine(
        r#"
        import QtQuick
        import QtQuick.Controls.impl
        Item {
            IconLabel { icon.name: "folder" }
            IconImage { name: "folder" }
            IconImage { name: "folder"; source: "image://icon/own" }
        }
    "#,
    );
    add_image_provider(&e, "icon", Arc::new(Folder));
    let root = make(&e);
    let [label, image, own] = &item::children(&root)[..] else { panic!() };
    until(&e, || label.num(i::IMPLICIT_WIDTH) == 8. && image.num(i::IMPLICIT_WIDTH) == 8.);
    assert_eq!(label.num(i::IMPLICIT_HEIGHT), 4.);
    label.group(label.ty().slot(Atom::new("icon")).unwrap()).unwrap().set(dux_controls::buttons::icon::NAME, "");
    assert_eq!(label.num(i::IMPLICIT_WIDTH), 0.);
    for image in [image, own] {
        image.set(image.ty().slot(Atom::new("name")).unwrap(), "")
    }
    assert_eq!(&*image.string(image_base::SOURCE), "");
    assert_eq!(&*own.string(image_base::SOURCE), "image://icon/own");
    root.destroy();
    e.shut_down()
}
fn warnings(qml: &'static str, act: impl FnOnce(&Obj)) -> Vec<String> {
    let e = engine(qml);
    let told = Rc::new(RefCell::new(vec![]));
    let to = told.clone();
    e.on_warning(move |e| to.borrow_mut().push(e.to_string()));
    let o = make(&e);
    act(&o);
    o.destroy();
    e.shut_down();
    told.take()
}
fn call(o: &Obj, name: &str) {
    let Some(Member::Method(method)) = o.member(Atom::new(name)) else { unreachable!() };
    o.call_method(method, &[]).unwrap();
}
#[test]
fn unsupported_types_say_so() {
    let told = warnings(
        r#"import QtQuick
import QtQuick.Controls.Basic
Item {
    Item { ContextMenu.menu: Menu {} }
    Item { ContextMenu.onRequested: position => {} }
    SelectionRectangle { target: TableView {} }
    SwipeDelegate { Item { SwipeDelegate.onClicked: {} } }
}"#,
        |_| (),
    );
    let lines: Vec<_> = told.iter().map(|w| w.split(':').nth(2).unwrap_or_default()).collect();
    assert_eq!(lines, ["4", "5", "6", "7"], "{told:?}");
    let unused = "import QtQuick.Controls.Basic\nTextField { ContextMenu.menu: null; SelectionRectangle {} }";
    assert_eq!(warnings(unused, |_| ()), [""; 0]);
}
#[test]
fn a_broken_swipe_side_is_told() {
    let told = warnings(
        r#"import QtQuick
import QtQuick.Controls.Basic
SwipeDelegate {
    swipe.left: Item { required property int count }
    function show() { swipe.open(SwipeDelegate.Left) }
}"#,
        |o| call(o, "show"),
    );
    assert!(matches!(&told[..], [one] if one.contains("count")), "{told:?}");
}
#[test]
fn a_popup_is_not_taken_for_a_child() {
    let told = warnings(
        r#"import QtQuick
import QtQuick.Controls.Basic
Item {
    Popup { id: p }
    Item { id: inner }
    ApplicationWindow { id: win }
    function add() {
        children.push(p)
        if (resources.length !== 2) throw new Error("it is a resource twice")
        win.contentData.push(inner)
        if (inner.parent !== win.contentItem) throw new Error("the window doesn't show it")
    }
}"#,
        |o| call(o, "add"),
    );
    assert!(matches!(&told[..], [no, _] if no.contains("Cannot append")), "{told:?}");
}
#[test]
fn what_a_function_throws_is_its_result() {
    let told = warnings(
        r#"import QtQuick
import QtQuick.Controls.Basic
Item {
    CheckBox { id: missing; checkState: Qt.Checked; nextCheckState: () => nope.x }
    CheckBox { id: nothing; checkState: Qt.Checked; nextCheckState: () => undefined }
    CheckBox { id: number; checkState: Qt.Checked; nextCheckState: () => { throw 2 } }
    SpinBox { id: error; textFromValue: () => nope.x }
    SpinBox { id: text; textFromValue: () => { throw "text" } }
    property string seen
    function show() {
        for (const box of [missing, nothing, number]) {
            box.click()
            seen += box.checkState + " " + box.checked + ";"
        }
        seen += error.displayText + ";" + text.displayText
    }
}"#,
        |o| {
            call(o, "show");
            // As Qt 6.12.1 has it, which gives no warnings.
            let seen = "0 false;0 false;2 true;ReferenceError: nope is not defined;text";
            assert_eq!(&*o.get_named("seen").unwrap().text(), seen);
        },
    );
    assert!(["4", "6", "7", "8"].iter().all(|n| told.iter().any(|w| w.contains(&format!(":{n}: ")))), "{told:?}");
}

#[test]
fn scroll_view_binding_sees_the_flickable_during_construction() {
    let e = engine(
        r#"import QtQuick
import QtQuick.Controls
ScrollView {
    id: view
    height: 80
    Binding { target: view.contentItem; property: "interactive"; value: col.implicitHeight > view.height }
    Column { id: col; Item { height: 20; width: 10 } }
}"#,
    );
    let o = make(&e);
    let f = o.obj(dux_controls::control::c::CONTENT).unwrap();
    assert!(!f.get_named("interactive").unwrap().truthy());
    o.set(i::HEIGHT, 10.);
    assert!(f.get_named("interactive").unwrap().truthy());
    o.destroy();
    e.shut_down();
}
