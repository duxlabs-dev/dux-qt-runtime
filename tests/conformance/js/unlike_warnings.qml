import QtQuick
Item {
    id: root
    property var t: ({ n: null, b: true, i: 3, d: 3.7, s: "x", o: { x: 1 }, a: [1], w: new Date(5), it: it, qt: q, cp: cp, p: Qt.point(1, 2), u: Qt.url("file:///a"), r: /a/, f: function () {}, l: root.children })
    Item { id: it }
    QtObject { id: q }
    Component { id: cp; Item {} }
    readonly property list<string> keys: ["n", "b", "i", "d", "s", "o", "a", "w", "it", "qt", "cp", "p", "u", "r", "f", "l"]
    Repeater {
        model: 16
        Item {
            required property int index
            readonly property string k: root.keys[index]
            Component.onCompleted: console.log("made", k, one.i, two.u, two.p)
            QtObject { id: one; property int i: root.t[k] }
            QtObject { id: two; property url u: root.t[k]; property point p: root.t[k]; property string s: root.t[k] }
            QtObject { property Rectangle r: root.t[k]; property Component c: root.t[k] }
            QtObject { property QtObject c: root.t[k]; property date w: root.t[k] }
            Image { visible: false; sourceSize: root.t[k]; fillMode: root.t[k]; focus: root.t[k]; z: root.t[k] }
        }
    }
    Item { property Rectangle r: it; property Rectangle s: q }
    Timer { running: true; interval: 1; onTriggered: Qt.quit() }
}
