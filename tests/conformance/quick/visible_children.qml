import QtQuick

Item {
    Item { id: a; objectName: "a" }
    Item { id: b; objectName: "b"; opacity: 0 }
    Item { id: c; objectName: "c"; visible: false }

    Component.onCompleted: {
        console.log(visibleChildren.length)
        a.visible = false
        c.visible = true
        console.log(visibleChildren.length, visibleChildren[0].objectName)
        Qt.quit()
    }
}
