import QtQuick

Item {
    property point pos: Qt.point(1, 2)

    Component.onCompleted: {
        let copy = pos
        copy.x = 8
        console.log(copy, pos)
        pos = Qt.point(3, 4)
        console.log(copy, pos)
        Qt.quit()
    }
}
