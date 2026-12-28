import QtQuick

Window {
    id: win
    width: 200; height: 100
    property var input: ["call open", "wait 50", "call report", "call close1", "call report", "call open", "wait 50", "call close2", "call report"]
    property bool keep: true
    function open() { visible = true }
    function close1() { console.log("close", close()) }
    function close2() { keep = false; console.log("close", close()) }
    function report() { console.log(visible, visibility, active, activeFocusItem === contentItem, contentItem.width, contentItem.height, contentItem.focus, contentItem.activeFocus) }
    onVisibleChanged: v => console.log("visible", visible, v)
    onVisibilityChanged: v => console.log("visibility", visibility, v)
    onActiveChanged: console.log("active", active)
    onActiveFocusItemChanged: console.log("focus", activeFocusItem)
    onClosing: e => { console.log("closing", e.accepted, visible); e.accepted = !keep }
    onWidthChanged: console.log("width", width)
    Component.onCompleted: { report(); console.log(flags, modality, title, color, opacity, x, y, maximumWidth, minimumWidth, transientParent, screen.name === Screen.name, contentOrientation) }
}
