use super::*;
use crate::{App, documents::Documents, url_of};
use dux_engine::model::{Change, Watcher};
use dux_services::env::Env;
use std::{fs, path::Path};

pub(super) fn open(app: &App, path: &Path) -> Result<(Engine, Obj), Vec<Error>> {
    let docs = Documents::open_with(path, None, Env::default(), None, Vec::new(), app);
    let engine = Engine::new(docs);
    dux_quick::register(&engine);
    app.install(&engine);
    let made = app.connect_services(&engine).and_then(|()| engine.create(&url_of(path)));
    match made {
        Ok(root) => Ok((engine, root)),
        Err(errors) => {
            engine.shut_down();
            Err(errors)
        }
    }
}

#[test]
fn existing_service() {
    let dir = tempfile::tempdir().unwrap();
    let service = dir.path().join("Shelf.qml");
    let file = dir.path().join("main.qml");
    fs::write(
        &service,
        r#"pragma Singleton
import QtQuick
QtObject {
    property int limit: 3
    property var tags: [{label: "old"}]
    readonly property ListModel books: ListModel {
        ListElement { title: "First" }
    }
    function append() { books.append({title: "Next"}) }
}"#,
    )
    .unwrap();
    fs::write(
        &file,
        r#"import QtQuick
QtObject {
    property string summary: Shelf.limit + "/" + Shelf.tags[0].label
    property string first: Shelf.books.get(0).title
    function add() { Shelf.limit++; Shelf.append() }
}"#,
    )
    .unwrap();
    let url = url_of(&service);
    let check = |name| {
        let url = url.clone();
        App::new().connect(move |e| {
            let shelf = singleton(e, &url)?;
            e.provide(Rc::new(QmlProperty::<i32>::bind(&shelf, name)?));
            Ok(())
        })
    };
    for (name, line) in [("missing", 3), ("tags", 5)] {
        let errors = open(&check(name), &file).err().unwrap();
        assert_eq!(errors[0].url.as_deref(), Some(url.as_str()));
        assert_eq!(errors[0].line, line);
        assert!(errors[0].message.contains(name));
    }
    let (engine, root) = open(&check("limit"), &file).unwrap();
    let limit = engine.provided::<QmlProperty<i32>>().unwrap();
    let shelf = singleton(&engine, &url).unwrap();
    let tags = QmlProperty::<Value>::bind(&shelf, "tags").unwrap();
    let js = engine.js();
    let Value::Js(list) = tags.read().unwrap() else { panic!() };
    let Value::Js(tag) = js.get(&list, "0") else { panic!() };
    assert_eq!(&*js.get(&tag, "label").text(), "old");
    tags.assign(js.array(&[js.object(&[("label", Value::str("new"))])])).unwrap();
    limit.assign(7).unwrap();
    assert_eq!(&*root.get_named("summary").unwrap().text(), "7/new");
    let books = shelf.get_named("books").unwrap().as_object().unwrap();
    let model = books.as_model().unwrap();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let changes = seen.clone();
    let watcher: Watcher = Rc::new(move |change| changes.borrow_mut().push(change.clone()));
    model.watch(&watcher);
    engine.invoke(&root, "add", &[]).unwrap().unwrap();
    assert_eq!(limit.read().unwrap(), 8);
    let title = Atom::new("title");
    assert_eq!(&*model.data(1, title).text(), "Next");
    assert!(model.set_data(0, title, Value::str("Revised")));
    assert_eq!(&*root.get_named("first").unwrap().text(), "Revised");
    assert_eq!(
        *seen.borrow(),
        [Change::Insert { at: 1, count: 1 }, Change::Data { at: 0, count: 1, roles: vec![title] },]
    );
    root.destroy();
    engine.shut_down();
    assert!(limit.read().is_err());
    assert!(limit.assign(8).is_err());
}

#[derive(QmlObject)]
#[qml(signal fn saved(value: i32), method fn save(value: i32))]
struct RustShelf {
    limit: i32,
}

impl RustShelf {
    fn save(o: &Obj, value: i32) {
        QmlProperty::bind(o, "limit").unwrap().assign(value).unwrap();
        Self::saved(o, value);
    }
}

#[test]
fn replace_service_and_restore() {
    let dir = tempfile::tempdir().unwrap();
    let service = dir.path().join("Shelf.qml");
    let file = dir.path().join("main.qml");
    fs::write(
        &service,
        r#"pragma Singleton
        import QtQuick
        QtObject {
            property int limit
            signal saved(int value)
            function save(value) { limit = value; saved(value) }
        }
    "#,
    )
    .unwrap();
    fs::write(
        &file,
        r#"import QtQuick
        Item {
            id: root
            property int seen: -1
            property int current: Shelf.limit
            Connections {
                target: Shelf
                function onSaved(value) { root.seen = value }
            }
            Component.onCompleted: Shelf.save(7)
        }
    "#,
    )
    .unwrap();
    let url = url_of(&service);
    for native in [false, true, false] {
        let mut app = App::new().register(|e| RustShelf::register(e, "Test.Native"));
        if native {
            app = app.replace_singleton(&url, "Test.Native", "RustShelf");
        }
        let (e, root) = open(&app, &file).unwrap();
        let shelf = singleton(&e, &url).unwrap();
        assert_eq!(shelf.ty().class.name == "RustShelf", native);
        if native {
            assert_eq!(RustShelf::from_qml(&shelf).limit, 7);
        }
        for (name, value) in [("current", 7.), ("seen", 7.)] {
            assert_eq!(root.get_named(name).unwrap().number(), value);
        }
        e.invoke(&shelf, "save", &[Value::Number(12.)]).unwrap().unwrap();
        assert_eq!(root.get_named("current").unwrap().number(), 12.);
        assert_eq!(root.get_named("seen").unwrap().number(), 12.);
        root.destroy();
        e.shut_down();
    }
}
