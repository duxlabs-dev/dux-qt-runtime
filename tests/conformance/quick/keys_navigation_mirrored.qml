import QtQuick
import QtQuick.Controls

// Left and Right change places in a mirrored item, also past one that can't have the focus.
Window {
    visible: true; width: 200; height: 80
    property var input: ["call told", "key Left", "call told", "key Right", "call told", "call inherit", "key Right", "call told", "call skip", "key Left", "call told", "call again", "key Up", "call told"]
    function told() { console.log(activeFocusItem.objectName, activeFocusItem.focusReason === Qt.TabFocusReason, activeFocusItem.focusReason === Qt.BacktabFocusReason) }
    function inherit() { inner.forceActiveFocus() }
    function skip() { b.enabled = false; a.forceActiveFocus() }
    function again() { a.forceActiveFocus() }
    Control {
        id: a; objectName: "a"; focus: true
        LayoutMirroring.enabled: true
        KeyNavigation.left: c; KeyNavigation.right: b; KeyNavigation.up: c
    }
    Control {
        id: b; objectName: "b"
        LayoutMirroring.enabled: true
        KeyNavigation.right: d
    }
    Control { id: c; objectName: "c" }
    Control { id: d; objectName: "d" }
    Item {
        LayoutMirroring.enabled: true; LayoutMirroring.childrenInherit: true
        Control { id: inner; objectName: "inner"; KeyNavigation.left: c; KeyNavigation.right: b }
    }
}
