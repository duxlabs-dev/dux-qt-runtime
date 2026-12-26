import QtQuick

Item {
    Component.onCompleted: {
        console.log(typeof Qt, typeof Math, typeof console, typeof JSON, typeof Number, typeof qsTr)
        console.log(Math.max(2, 4), Qt.point(2, 4), qsTr("hello"))
        Qt.quit()
    }
}
