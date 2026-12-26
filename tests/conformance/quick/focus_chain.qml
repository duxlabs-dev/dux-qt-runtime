import QtQuick

Item {
    id: root; objectName: "root"
    Item { id: a; objectName: "a"; activeFocusOnTab: true; Item { id: b; objectName: "b"; activeFocusOnTab: true } }
    Item { id: c; objectName: "c" }
    Component.onCompleted: {
        console.log(a.nextItemInFocusChain()?.objectName, a.nextItemInFocusChain(false)?.objectName, b.nextItemInFocusChain()?.objectName, c.nextItemInFocusChain()?.objectName)
        c.focus = true; console.log(c.focus, c.activeFocus)
        a.focus = true; console.log(a.focus, c.focus)
        c.forceActiveFocus(); console.log(a.focus, c.focus, c.activeFocus)
        Qt.quit()
    }
}
