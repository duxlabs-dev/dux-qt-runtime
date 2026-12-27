use super::*;

#[derive(QmlView)]
#[qml(method fn first(items: Rc<[Record]>) -> Record)]
struct Ledger {
    tags: Rc<[String]>,
    days: Rc<[Record]>,
}

impl Ledger {
    fn first(_: &Obj, items: Rc<[Record]>) -> Record {
        items.first().cloned().unwrap_or_default()
    }

    fn render(&self, _: &mut Cx<Self>) -> El {
        el()
    }
}

pub(super) fn register(engine: &Engine) {
    Ledger::register(engine, "Test.Native");
}

fn read<T>(ledger: &Obj, read: impl FnOnce(&Ledger) -> T) -> T {
    Mount::<Ledger>::inspect(ledger, read).unwrap()
}

#[test]
fn a_view_reads_arrays_of_objects() {
    let (engine, scene, root) = scene(
        &Offscreen::default(),
        r##"
        import QtQuick
        import Test.Native
        Item {
            property var days: [{ name: "Monday", notes: [{ ink: "#ff0000", isDone: true }, { size: 1.5 }] }, null]
            property alias ledger: ledger
            property bool isSame: ledger.first(days) === days[0]
            QtObject { id: extra; property string name: "Object" }
            function change() { ledger.tags = ["c"]; days = [extra] }
            function clear() { ledger.tags = undefined; days = "text" }
            Ledger { id: ledger; tags: ["a", "b"]; days: parent.days }
        }
    "##,
    );
    scene.frame(Instant::now());
    let ledger = root.get_named("ledger").unwrap().as_object().unwrap().clone();
    let names = || read(&ledger, |s| s.days.iter().map(|day| day.get::<String>("name")).collect::<Vec<_>>());
    assert_eq!(read(&ledger, |s| s.tags.clone())[..], ["a", "b"]);
    assert_eq!(names(), ["Monday", ""]);
    let notes = read(&ledger, |s| s.days[0].get::<Rc<[Record]>>("notes"));
    assert_eq!(notes[0].get::<super::super::Color>("ink"), super::super::Color::from_u8(255, 0, 0, 255));
    assert_eq!([notes[0].get::<bool>("isDone"), notes[1].get("isDone")], [true, false]);
    assert_eq!([notes[0].get::<f32>("size"), notes[1].get("size")], [0., 1.5]);
    assert!(root.get_named("isSame").unwrap().truthy());

    engine.invoke(&root, "change", &[]).unwrap().unwrap();
    assert_eq!(read(&ledger, |s| s.tags.clone())[..], ["c"]);
    assert_eq!(names(), ["Object"]);
    engine.invoke(&root, "clear", &[]).unwrap().unwrap();
    assert!(read(&ledger, |s| s.tags.is_empty() && s.days.is_empty()));
    root.destroy();
    engine.shut_down();
}
