use super::*;

pub(super) fn register(engine: &Engine) {
    Driven::register(engine, "Test.Native");
}

#[derive(QmlView)]
#[qml(
    instant,
    signal fn row_pressed(index: i32),
    signal fn row_opened(index: i32),
    signal fn row_dragged(index: i32),
    method fn scroll_with(flickable: Value)
)]
struct Driven {
    #[qml(model)]
    model: QmlModel,
    #[qml(function)]
    label: QmlFunction,
    #[qml(events)]
    events: Events,
}

impl Driven {
    fn scroll_with(o: &Obj, flickable: Value) {
        Mount::<Self>::scroll_in(o, "rows", &flickable.as_object().unwrap());
    }

    fn row(&self, index: usize) -> El {
        let at = index as i32;
        let label = self.label.call::<String>(&[Value::from(f64::from(at))]);
        let row = el()
            .key(label)
            .w_full()
            .h(20.)
            .on_press(move |s: &mut Self| s.row_pressed(at))
            .on_double_press(move |s: &mut Self| s.row_opened(at))
            .on_drag(move |s: &mut Self, drag: &mut rune::Drag, _| {
                if drag.phase == rune::Phase::Move {
                    s.row_dragged(at);
                }
            });
        rune::col().w_full().child(row)
    }

    fn render(&self, _: &mut Cx<Self>) -> El {
        rune::col().key("rows").w_full().h_full().scroll(rune::ScrollSpec { stick_bottom: false }).child(
            rune::col().w_full().virtual_rows(
                self.model.len(),
                20.,
                |s: &Self, index| s.model.get::<String>(index, "name").into(),
                Self::row,
            ),
        )
    }
}

const LIST: &str = r#"
    import QtQuick
    import Test.Native
    Flickable {
        id: view
        property alias list: list
        property alias names: names
        property string mark: "row "
        property string told: ""
        width: 60; height: 40
        contentHeight: names.count * 20
        ListModel { id: names }
        Driven {
            id: list
            y: view.contentY
            width: 60; height: 40
            model: names
            label: {
                const mark = view.mark;
                return index => mark + names.get(index).name;
            }
            onRowPressed: index => view.told += `pressed ${index} `
            onRowOpened: index => view.told += `opened ${index} `
            onRowDragged: index => view.told += `dragged ${index} `
            Component.onCompleted: scrollWith(view)
        }
        function fill(count) {
            names.clear();
            for (let i = 0; i < count; i++)
                names.append({ name: `${i}` });
        }
        function rename(index, name) { names.setProperty(index, "name", name) }
        function useArray(name) {
            list.model = [{name: name, item: {title: name}}, {name: "second"}];
            list.label = index => list.model[index].name;
        }
        function lose() { list.label = () => nothing.here }
        function misuse() { list.model = view }
    }
"#;

struct Stage {
    engine: Engine,
    scene: Scene,
    view: Obj,
    list: Obj,
    time: Cell<u64>,
}

impl Stage {
    fn new() -> Self {
        let (engine, scene, view) = scene(&Offscreen::default(), LIST);
        scene.set_size(Size::new(60., 40.));
        scene.set_active(true);
        let list = view.get_named("list").unwrap().as_object().unwrap();
        let stage = Self { engine, scene, view, list, time: Cell::new(1000) };
        stage.ask("fill", &[Value::from(8.)]);
        stage
    }

    fn ask(&self, method: &str, arguments: &[Value]) {
        self.engine.invoke(&self.view, method, arguments).unwrap().unwrap();
        self.frame();
    }

    fn frame(&self) {
        self.scene.frame(Instant::now());
        self.scene.frame(Instant::now());
    }

    fn top_of(&self, key: &str) -> Option<f64> {
        Mount::<Driven>::place_of(&self.list, key).map(|place| place.y)
    }

    fn scroll(&self, y: f64) {
        self.view.set(self.view.ty().slot(Atom::new("contentY")).unwrap(), y);
        self.frame();
    }

    fn at(&self, y: f64, input: impl FnOnce(Point, u64) -> InputEvent) {
        let time = self.time.replace(self.time.get() + 16);
        self.scene.input(&input(Point::new(30., y), time));
    }

    fn press(&self, y: f64) {
        let (button, modifiers) = (Button::LEFT, Modifiers::NONE);
        self.at(y, |pos, time_ms| InputEvent::PointerPress { pos, button, modifiers, time_ms });
    }

    fn release(&self, y: f64) {
        let (button, modifiers) = (Button::LEFT, Modifiers::NONE);
        self.at(y, |pos, time_ms| InputEvent::PointerRelease { pos, button, modifiers, time_ms });
        self.frame();
    }

    fn told(&self) -> String {
        self.view.get_named("told").unwrap().text().to_string()
    }

    fn close(self) {
        self.view.destroy();
        self.engine.shut_down();
    }
}

#[test]
fn a_view_draws_what_a_qml_model_and_function_give() {
    let stage = Stage::new();
    assert_eq!((stage.top_of("row 0"), stage.top_of("row 1")), (Some(0.), Some(20.)));
    stage.ask("rename", &[Value::from(1.), Value::str("one")]);
    assert_eq!((stage.top_of("row 1"), stage.top_of("row one")), (None, Some(20.)));
    stage.view.set(stage.view.ty().slot(Atom::new("mark")).unwrap(), Value::str("line "));
    stage.frame();
    assert_eq!((stage.top_of("row one"), stage.top_of("line one")), (None, Some(20.)));
    stage.ask("fill", &[Value::from(1.)]);
    assert_eq!((stage.top_of("line 0"), stage.top_of("line one")), (Some(0.), None));
    stage.close();
}

#[test]
fn a_view_reads_array_roles_and_follows_replacement() {
    let stage = Stage::new();
    stage.ask("useArray", &[Value::str("first")]);
    let read = || {
        Mount::<Driven>::inspect(&stage.list, |s| {
            let item = s.model.get::<Record>(0, "item");
            let second = s.model.get::<Record>(1, "modelData");
            assert_eq!(s.model.len(), 2);
            assert_eq!(s.model.get::<String>(1, "name"), "second");
            assert_eq!(second.get::<String>("name"), "second");
            assert_eq!(s.model.get::<String>(2, "name"), "");
            (s.model.revision(), item.get::<String>("title"))
        })
        .unwrap()
    };
    let (revision, name) = read();
    assert_eq!(name, "first");
    assert_eq!(stage.top_of("first"), Some(0.));
    stage.ask("useArray", &[Value::str("changed")]);
    let (next, name) = read();
    assert_ne!(revision, next);
    assert_eq!(name, "changed");
    assert_eq!(stage.top_of("changed"), Some(0.));
    stage.close();
}

#[test]
fn a_wrong_model_or_function_warns_and_draws_nothing() {
    let stage = Stage::new();
    let log = Rc::new(RefCell::new(Vec::new()));
    let heard = log.clone();
    stage.engine.on_warning(move |e| heard.borrow_mut().push(e.to_string()));
    stage.ask("lose", &[]);
    assert!(log.borrow().iter().any(|e| e.contains("nothing is not defined")), "{:?}", log.borrow());
    log.borrow_mut().clear();
    stage.ask("misuse", &[]);
    assert!(log.borrow().iter().any(|e| e.contains("Flickable is no model")), "{:?}", log.borrow());
    assert_eq!(Mount::<Driven>::inspect(&stage.list, |s| s.model.len()), Some(0));
    stage.close();
}

#[test]
fn a_flickable_of_the_app_scrolls_a_native_list() {
    let stage = Stage::new();
    stage.scroll(50.);
    assert_eq!((stage.top_of("row 2"), stage.top_of("row 3")), (Some(-10.), Some(10.)));
    stage.at(10., |pos, time_ms| wheel(pos, -120., None, ScrollPhase::None, time_ms));
    stage.frame();
    assert_eq!(stage.top_of("row 2"), Some(-10.), "the view leaves the wheel to the Flickable");
    stage.ask("fill", &[Value::from(2.)]);
    stage.scroll(0.);
    stage.ask("fill", &[Value::from(20.)]);
    stage.scroll(300.);
    assert_eq!(stage.top_of("row 15"), Some(0.));
    stage.close();
}

#[test]
fn a_double_click_counts_by_its_events_while_the_app_is_busy() {
    let stage = Stage::new();
    stage.press(10.);
    std::thread::sleep(Duration::from_millis(510));
    stage.release(10.);
    stage.press(10.);
    stage.release(10.);
    assert_eq!(stage.told(), "pressed 0 pressed 0 opened 0 ");
    stage.close();
}

#[test]
fn a_row_in_a_flickable_hears_a_press_a_second_one_and_a_drag() {
    let stage = Stage::new();
    stage.scroll(20.);
    for _ in 0..2 {
        stage.press(10.);
        stage.release(10.);
    }
    assert_eq!(stage.told(), "pressed 1 pressed 1 opened 1 ");
    stage.press(10.);
    stage.at(24., |pos, time_ms| InputEvent::PointerMove { pos, modifiers: Modifiers::NONE, time_ms });
    stage.release(24.);
    assert_eq!(stage.told(), "pressed 1 pressed 1 opened 1 dragged 1 ");
    assert_eq!(number(&stage.view, "contentY"), 20.);
    stage.close();
}
