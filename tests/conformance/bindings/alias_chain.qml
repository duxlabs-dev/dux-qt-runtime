import QtQuick

Item {
    id: root
    property alias first: child.width
    property alias second: root.first
    Item { id: child; width: 2 }
    onFirstChanged: console.log("first", first)
    onSecondChanged: console.log("second", second)

    Component.onCompleted: {
        second = 8
        child.width = 5
        Qt.quit()
    }
}
