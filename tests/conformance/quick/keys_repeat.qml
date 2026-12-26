import QtQuick

Window {
    visible: true; width: 120; height: 80
    property var input: ["keydown A shift", "keyup A shift", "keydown Up", "call go", "keyup Up", "key Up"]
    function go() { b.forceActiveFocus() }
    Item { focus: true; Keys.onPressed: e => console.log("a", e.key); Keys.onReleased: e => console.log("a released", e.key) }
    Item { id: b; Keys.onPressed: e => console.log("b", e.key); Keys.onReleased: e => console.log("b released", e.key) }
}
