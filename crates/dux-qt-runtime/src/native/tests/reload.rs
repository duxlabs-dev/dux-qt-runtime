use super::*;
use crate::{App, url_of};
use std::fs;

#[derive(QmlView)]
struct Meter {
    level: i32,
    #[qml(local)]
    visits: usize,
}

impl Meter {
    fn render(&self, _: &mut Cx<Self>) -> El {
        el().size(self.level as f32, 8.)
    }
}

fn snapshot(root: &Obj) -> (i32, usize) {
    Mount::<Meter>::inspect(&item::children(root)[0], |s| (s.level, s.visits)).unwrap()
}

#[test]
fn handover_keeps_only_persistent_data() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("main.qml");
    let source = r#"import QtQuick
        import Quickshell
        import Test.Native
        Item {
            width: 40
            PersistentProperties {
                id: store
                reloadableId: "meter"
                property int level: 2
            }
            Meter { level: store.level }
            function raise() { store.level = 8 }
        }
    "#;
    let text = Offscreen::default().text();
    let app = App::new().register(move |e| {
        let desktop = Desktop::with_renderer(text.clone(), 1., GraphicsApi::Unknown);
        e.provide(Rc::new(Host::new(desktop)));
        dux_shell::register(e);
        Meter::register(e, "Test.Native");
    });
    let load = |qml: &str| {
        fs::write(&file, qml).unwrap();
        services::open(&app, &file)
    };
    let (old, first) = load(source).unwrap();
    dux_shell::reload(&first, None);
    old.invoke(&first, "raise", &[]).unwrap().unwrap();
    let meter = &item::children(&first)[0];
    assert!(Mount::<Meter>::update(meter, |s, _| s.visits += 1));
    let errors = load("import QtQuick\nItem { missing: 1 }").err().unwrap();
    assert_eq!(errors[0].url.as_deref(), Some(url_of(&file).as_str()));
    assert_eq!(snapshot(&first), (8, 1));
    let updated = source.replace("width: 40", "width: 50");
    let (new, second) = load(&updated).unwrap();
    dux_shell::reload(&second, Some(&first));
    first.destroy();
    old.shut_down();
    dux_shell::post_reload(&new);
    assert!(!Mount::<Meter>::update(meter, |_, _| unreachable!()));
    assert_eq!(second.num(item::item::WIDTH), 50.);
    assert_eq!(snapshot(&second), (8, 0));
    let (hard, third) = load(&updated).unwrap();
    dux_shell::reload(&third, None);
    assert_eq!(snapshot(&third), (2, 0));
    second.destroy();
    new.shut_down();
    third.destroy();
    hard.shut_down();
}
