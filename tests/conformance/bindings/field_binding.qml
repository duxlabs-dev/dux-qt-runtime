import QtQuick

Item {
    property int n: 4
    property point pos: Qt.point(n, n + 2)

    Component.onCompleted: {
        console.log(pos)
        pos.x = 9
        n++
        console.log(pos)
        Qt.quit()
    }
}
