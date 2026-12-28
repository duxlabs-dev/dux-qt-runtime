import QtQuick

Window {
    id: win
    width: 200; height: 100; visible: true; color: "red"
    property var input: ["wait 30", "call report"]
    function report() {
        console.log(win.contentItem.children.length, data.length, inner.transientParent === win, inner.visible, inner.x, inner.y, timer.interval)
        console.log(item.parent === win.contentItem, item.x, win.contentItem.parent, win.contentItem.enabled, win.contentItem.visible, win.color)
        inner.transientParent = null
        console.log(inner.transientParent, inner.visible)
    }
    Item { id: item; anchors.centerIn: parent; width: 10; height: 10 }
    Window { id: inner; width: 50; height: 50; visible: true }
    Timer { id: timer; interval: 7 }
}
