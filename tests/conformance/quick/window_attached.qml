import QtQuick

Window {
    id: win
    width: 200; height: 100; visible: true
    property var input: ["call report", "call remove", "call report", "call give", "call report"]
    function report() {
        const w = inner.Window
        console.log(w.window === win, w.active, w.width, w.height, w.visibility, w.activeFocusItem === win.activeFocusItem, w.contentItem === win.contentItem)
    }
    function remove() { inner.parent = null }
    function give() { inner.parent = other }
    Item { id: other
        Item {
            id: inner
            Window.onWindowChanged: console.log("window", Window.window === win)
            Window.onActiveChanged: console.log("active", Window.active)
            Window.onWidthChanged: console.log("width", Window.width)
        }
    }
    Component.onCompleted: { report(); console.log(win.contentItem.Window.window === win, Window.window === win) }
}
