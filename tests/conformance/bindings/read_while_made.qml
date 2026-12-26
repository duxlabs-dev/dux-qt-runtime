// Code that reads a property runs its waiting binding, also while the objects are still being made.
import QtQuick
import QtQuick.Controls
import QtQuick.Window
Window {
    id: win
    visible: true; width: 300; height: 200
    component Fade: Item {
        id: fade
        objectName: "fade"
        required property Flickable view
        parent: view
        onParentChanged: { console.log("fade in", parent?.objectName, "of", fade.view?.objectName); if (parent === view) view.contentItem.parent = content }
        Item { id: content; objectName: "holder" }
        Item { objectName: "strip"; parent: fade.view }
    }
    component Bar: ScrollBar {
        id: bar
        property Flickable flick: null
        property bool can: flick ? flick.contentHeight > flick.height : false
        property var place: flick && policy !== ScrollBar.AlwaysOff ? ({host: flick.parent}) : null
        onParentChanged: console.log(objectName, "in", parent?.objectName)
        policy: can ? ScrollBar.AsNeeded : ScrollBar.AlwaysOff
        Binding on parent { when: bar.flick !== null; value: bar.place?.host ?? bar.flick }
    }
    Item { objectName: "outer"
        Flickable { id: a; objectName: "a"; width: 50; height: 50; ScrollBar.vertical: ScrollBar { objectName: "v" } ScrollBar.horizontal: ScrollBar { objectName: "h" } Item { objectName: "one" } Fade { view: a } Item { objectName: "two" } }
        Flickable { id: b; objectName: "b"; width: 50; height: 50; Item { objectName: "one" } Fade { view: b } ScrollBar.vertical: ScrollBar { objectName: "v" } ScrollBar.horizontal: ScrollBar { objectName: "h" } }
        Flickable { id: c; objectName: "c"; width: 50; height: 50; ScrollBar.vertical: Bar { flick: c; objectName: "v" } ScrollBar.horizontal: Bar { flick: c; objectName: "h" } Fade { view: c } }
        Flickable { id: d; objectName: "d"; width: 50; height: 50; Fade { view: d } Item { parent: d; objectName: "p1" } Item { parent: d; objectName: "p2" } }
        Item { id: e; objectName: "e"; Item { objectName: "x"; parent: e } Item { objectName: "y"; parent: d.parent; Component.onCompleted: parent = e } Item { objectName: "z" } }
    }
    function names(i) { return Array.from(i.children).map(c => (c.objectName || "content") + (c.children.length ? "(" + names(c) + ")" : "")).join() }
    Timer { interval: 100; running: true; onTriggered: { [a, b, c, d, e].forEach(f => console.log(f.objectName, names(f))); Qt.quit() } }
}
