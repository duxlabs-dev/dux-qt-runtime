import QtQuick

Item {
    QtObject { id: test; objectName: "named"; property int x: 7 }
    Item { id: child }

    Component.onCompleted: {
        console.log(test, child, [test, child], this)
        Qt.quit()
    }
}
