import QtQuick

// What a handler of onDestruction lets go is told of its own destruction only once.
Item {
    id: root

    component Part: Item {
        property string name
        Component.onDestruction: console.log("gone", name)
        Item { Component.onDestruction: console.log("gone inside", parent?.name) }
    }

    Component {
        id: loading
        Item {
            id: w
            property bool on: true
            property int count: 2
            Component.onDestruction: { console.log("w"); w.on = false; w.count = 0; console.log("w done") }
            Loader { active: w.on; sourceComponent: Part { name: "loaded" } }
            Repeater { model: w.count; Part { name: "row " + index } }
            Part { name: "child" }
        }
    }
    Component {
        id: destroying
        Item {
            id: d
            property Item made: one.createObject(d, { name: "made" })
            Component.onDestruction: { console.log("d"); made.destroy(); inner.destroy(); console.log("d done") }
            Component { id: one; Part {} }
            Loader { id: inner; sourceComponent: Part { name: "in inner" } }
        }
    }

    Loader { id: first; sourceComponent: loading }
    Loader { id: second; sourceComponent: destroying }

    Component.onCompleted: { const o = loading.createObject(root); o.destroy() }
    Timer { running: true; interval: 50; onTriggered: { console.log("-- loading"); first.active = false } }
    Timer { running: true; interval: 100; onTriggered: { console.log("-- destroying"); second.active = false } }
    Timer { running: true; interval: 200; onTriggered: Qt.quit() }
}
