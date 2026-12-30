import QtQuick

Item {
    QtObject { id: obj; objectName: "test"; property int a: 5; property var nested: [1,2]; signal ping(); function fn() {} }

    Component.onCompleted: {
        console.log(JSON.stringify(obj))
        Qt.quit()
    }
}
