import QtQuick

Item {
    Item {
        id: child
        anchors { left: parent.left; margins: 8; topMargin: 4 }
    }

    Component.onCompleted: {
        console.log(child.anchors.leftMargin, child.anchors.topMargin, child.x)
        Qt.quit()
    }
}
