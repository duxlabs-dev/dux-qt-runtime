import QtQuick

Item {
    property point pos: Qt.point(1, 2)
    property real result: { console.log("read"); return pos.x }

    Component.onCompleted: {
        pos.y++
        pos.x++
        console.log(result)
        Qt.quit()
    }
}
