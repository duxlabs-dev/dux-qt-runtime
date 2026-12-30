import QtQuick

Item {
    QtObject { id: obj; property int n: 4 }
    property var saved: obj

    Component.onCompleted: {
        console.log(saved === obj, saved == obj, Qt.isQtObject(saved), Qt.isQtObject({}))
        saved.n++
        console.log(obj.n)
        Qt.quit()
    }
}
