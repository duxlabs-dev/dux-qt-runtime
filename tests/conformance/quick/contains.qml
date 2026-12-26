import QtQuick

Item {
    width: 20; height: 30

    Component.onCompleted: {
        for (let p of [Qt.point(0,0),Qt.point(19,29),Qt.point(20,30),Qt.point(-1,2)]) console.log(p, contains(p))
        Qt.quit()
    }
}
