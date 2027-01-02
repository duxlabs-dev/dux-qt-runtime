//! What JavaScript keeps of the names it read in a QML scope, against everything that can change them. The results are
//! recorded from Qt 6.12.1, called in this order on one object.
#[path = "common/input.rs"]
mod input;

use input::Input;
use std::sync::Arc;

use dux_engine::Engine;
use dux_qml::unit::{Tree, Unit};

const URL: &str = "file:///Kept.qml";

fn check(qml: &str, calls: &[(&str, &str)]) {
    let unit: Tree = dux_qml::compile(URL, qml).map(|u| u.tree().expect("a unit can be read")).unwrap();
    for native in [true, false] {
        let mut unit = unit.clone();
        if !native {
            for f in &mut unit.functions {
                f.native = None;
            }
        }
        let e = Engine::new(Input(Arc::new(Unit::from(&unit))));
        e.on_warning(|err| panic!("{err}"));
        let o = e.create(URL).unwrap();
        for (name, expected) in calls {
            let got = e.invoke(&o, name, &[]).unwrap().unwrap().text();
            assert_eq!(&*got, *expected, "{name}, native code: {native}");
            // What was told to end does so now.
            e.poll();
        }
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn names_are_read_again_after_a_change() {
    check(
        include_str!("data/Kept.qml"),
        &[
            ("own", "0,0,a,1,2,a1,1,2,a1,2,4,a12,2,4,a12,3,6,a123"),
            ("byName", "3,6,5,10,5,10,7,14,7,14,9,18"),
            ("byChild", "9,1,19,2,12357919,19,2,29,3,35791929,29,3,39,4,79192939"),
            ("bySignal", "39,139,278,139,239,478"),
            ("byFunction", "239,244,244,488,244,249,249,498,249,254,254,508"),
            ("byCallback", "254,255,510,255,257,514,257,260,520"),
            ("byGetter", "260,261,261,262,262"),
            ("byReplace", "a262a263a264265"),
            ("byValue", "265,2,268,268,2,271"),
            ("ofList", "2,3,4,4,5,6"),
            ("byChildReplaced", "true,true,true"),
            (
                "own",
                "271,542,65268271,272,544,68271272,272,544,68271272,273,546,71272273,273,546,71272273,274,548,72273274",
            ),
        ],
    );
}

/// The same through an object. `data/Members.out` has what Qt prints for each call.
#[test]
fn members_are_read_again_after_a_change() {
    let names = [
        "own",
        "byChild",
        "bySignal",
        "byMethod",
        "byValue",
        "byChild2",
        "byNative",
        "byGarbage",
        "byGetter",
        "watched",
        "own",
        "unheard",
        "unheard",
        "ending",
        "ended",
        "ended",
    ];
    let expected: Vec<&str> = include_str!("data/Members.out").lines().collect();
    assert_eq!(names.len(), expected.len());
    let calls: Vec<_> = names.into_iter().zip(expected).collect();
    check(include_str!("data/Members.qml"), &calls);
}

/// The handler is given its parameters, and so has a scope of its own.
#[test]
fn a_closure_of_a_handler_outlives_its_object() {
    let qml = "import QtQml
        QtObject {
            id: root
            property var f
            property QtObject other: QtObject { id: other; objectName: 'other' }
            property QtObject child: QtObject {
                signal go(int x)
                onGo: { root.f = () => [other.objectName, x, typeof root.f].join() }
            }
            function leave() { child.go(5); child.destroy(); return f() }
            function ask() { return f() + f() }
        }";
    let unit: Tree = dux_qml::compile(URL, qml).map(|u| u.tree().expect("a unit can be read")).unwrap();
    let e = Engine::new(Input(Arc::new(Unit::from(&unit))));
    e.on_warning(|_| ());
    let o = e.create(URL).unwrap();
    for (name, expected) in [("leave", "other,5,function"), ("ask", "other,5,functionother,5,function")] {
        assert_eq!(&*e.invoke(&o, name, &[]).unwrap().unwrap().text(), expected);
        e.poll();
    }
    o.destroy();
    e.shut_down();
}
