import QtQuick

Item {
    property rect box: Qt.rect(2, 3, 4, 5)
    onBoxChanged: console.log("changed", box)

    Component.onCompleted: {
        box.x = 7
        box.height += 3
        console.log(box.left, box.right, box.top, box.bottom)
        Qt.quit()
    }
}
