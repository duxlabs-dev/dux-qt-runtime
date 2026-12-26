import QtQuick

Item {
    Item { width: 20; height: 20; objectName: "back" }
    Item { id: front; width: 20; height: 20; objectName: "front"; opacity: 0 }

    Component.onCompleted: {
        console.log(childAt(1, 1).objectName)
        front.opacity = 1
        front.enabled = false
        console.log(childAt(1, 1).objectName)
        Qt.quit()
    }
}
