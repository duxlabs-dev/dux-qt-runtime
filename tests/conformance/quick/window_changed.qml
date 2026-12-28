import QtQuick

Window {
    id: w
    visible: true
    width: 50
    height: 50
    objectName: "w"

    property var input: ["wait 30", "call out", "wait 30", "call back", "wait 30"]

    function out() { c.parent = null; }
    function back() { c.parent = w.contentItem; }

    Item {
        id: c
        onWindowChanged: w => console.log("window", w ? w.objectName : w)
        onParentChanged: console.log("parent")

        Item { onWindowChanged: w => console.log("window of the child", w ? w.objectName : w) }
    }
}
