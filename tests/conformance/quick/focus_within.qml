import QtQuick

Window {
    id: win
    width: 400; height: 300; visible: true
    FocusScope {
        id: first; focus: true
        Item { id: a; focus: true; onActiveFocusChanged: console.log("a", activeFocus) }
        Item { id: sibling; onActiveFocusChanged: console.log("sibling", activeFocus) }
    }
    FocusScope {
        id: second
        Item { id: b; focus: true; onActiveFocusChanged: console.log("b", activeFocus) }
    }
    function report() {
        console.log(first.focus, first.activeFocus, a.focus, a.activeFocus, second.focus, second.activeFocus, b.focus, b.activeFocus)
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            win.report()
            sibling.forceActiveFocus()
            win.report()
            Qt.quit()
        }
    }
}
