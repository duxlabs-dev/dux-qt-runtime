import QtQuick

Item {
    property point pos: Qt.point(4, 7)

    Component.onCompleted: {
        let {x, y} = pos
        let [a, , c] = [1, 2, 3]
        console.log(x, y, a, c)
        Qt.quit()
    }
}
