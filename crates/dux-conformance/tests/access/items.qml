import QtQuick

Window {
    visible: true; width: 400; height: 300; title: "Main"
    component Named: Item { width: 20; height: 10 }

    Text { text: "plain" }
    Named { Accessible.name: "first"; z: 3 }
    Named { y: 10; Accessible.name: "second"; z: 1 }
    Named { y: 20; Accessible.name: "behind"; z: -1 }
    Named { y: 30; Accessible.name: "hidden"; visible: false }
    Named { y: 40; Accessible.name: "clear"; opacity: 0 }
    Named { y: 50; Accessible.name: "off"; enabled: false; Named { Accessible.name: "in off"; Accessible.role: Accessible.Button } }
    Named { y: 60; Accessible.name: "ignored"; Accessible.ignored: true; Named { x: 5; Accessible.name: "in ignored" } }
    Named { x: 30; y: 60; Named { x: 5; Accessible.name: "in bare" } }
    Named { y: 70; Accessible.name: "outer"; Named { x: 4; Accessible.name: "inner"; Named { Accessible.name: "innermost" } } }
    Item { x: 60; y: 5; Accessible.name: "empty" }
    Item { x: 60; y: 5; width: 50; height: 40; Item { x: 1; y: 2; Accessible.name: "empty in sized" } }
    Item { x: 60; y: 5; width: 50; height: 40; Item { x: 1; y: 2; width: 5; Accessible.name: "flat" } }
    Item { x: 60; y: 50; implicitWidth: 7; implicitHeight: 8; Accessible.name: "implied" }
    Named { x: 100; y: 100; scale: 2; Accessible.name: "scaled" }
    Named { x: 150; y: 100; rotation: 90; Accessible.name: "turned" }
    Named { x: 0.6; y: 100.4; width: 10.5; height: 10.5; Accessible.name: "fraction" }
    Named { x: 500; Accessible.name: "outside" }
    Named { x: 395; Accessible.name: "partly outside" }
    Item { x: 200; y: 100; width: 50; height: 50; clip: true
        Named { Accessible.name: "in clip" }
        Named { y: 45; Accessible.name: "partly in clip" }
        Named { y: 60; Accessible.name: "out of clip" }
    }
    Named { x: 300; Accessible.name: "<b>rich</b> &amp; name"; Accessible.description: "about it"; Accessible.id: "ident" }
    Named { id: later; x: 300; y: 20 }
}
//! e later.Accessible.name = "later"
//! e later.Accessible.name = "changed"; later.Accessible.role = Accessible.Button
//! e later.Accessible.ignored = true
//! e later.Accessible.ignored = false; later.x = 310
//! e later.visible = false
