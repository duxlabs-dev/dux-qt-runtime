import QtQuick

Item {
    width: 101; height: 53
    Item {
        id: box; width: 20; height: 8
        anchors.centerIn: parent
        anchors.horizontalCenterOffset: -3.5
        anchors.verticalCenterOffset: 2.5
    }

    Component.onCompleted: {
        console.log(box.x, box.y)
        box.anchors.alignWhenCentered = false
        console.log(box.x, box.y)
        width = 103; height = 55; box.width = 21; box.height = 9
        console.log(box.x, box.y)
        Qt.quit()
    }
}
