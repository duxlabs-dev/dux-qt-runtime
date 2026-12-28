import QtQuick

// A window that is active through its child has no item with the active focus until it gets the keyboard itself.
Window {
    id: root
    width: 200; height: 100; visible: true
    property var input: ["wait 30", "call look", "call openChild", "wait 60", "call look", "key A", "call focusIn", "call look", "key B", "call focusInner", "call look", "key C",
        "call focusOther", "call look", "call closeChild", "wait 60", "call look", "key D", "call openChild", "wait 60", "call look", "call letGo", "call look", "call closeChild", "wait 60", "call look", "key E"]
    function nameOf(i) { return i ? i.objectName || "content" : "none" }
    function look() { console.log(root.active, child.visible && child.active, "root", nameOf(root.activeFocusItem), "child", nameOf(child.activeFocusItem), "one", one.focus, one.activeFocus, "field", field.focus, field.activeFocus, "scope", scope.focus, scope.activeFocus, "inner", inner.focus, inner.activeFocus) }
    function openChild() { console.log("open"); child.visible = true; child.requestActivate() }
    function closeChild() { console.log("close"); child.visible = false; root.requestActivate() }
    function focusIn() { console.log("field"); field.forceActiveFocus() }
    function focusInner() { console.log("inner"); inner.forceActiveFocus() }
    function focusOther() { console.log("other"); other.forceActiveFocus() }
    function letGo() { console.log("let go"); inner.focus = false; scope.focus = false }
    onActiveFocusItemChanged: console.log("root item", nameOf(activeFocusItem))
    component Key: Item { Keys.onPressed: e => console.log(" ", objectName, e.text); onActiveFocusChanged: console.log(" ", objectName, activeFocus) }
    Key { id: one; objectName: "one"; focus: true }
    TextInput { id: field; objectName: "field"; onActiveFocusChanged: console.log("  field", activeFocus) }
    FocusScope { id: scope; objectName: "scope"; Key { id: inner; objectName: "inner" } }
    Window {
        id: child
        width: 100; height: 100
        Key { objectName: "of child"; focus: true }
        Key { id: other; objectName: "other" }
    }
}
