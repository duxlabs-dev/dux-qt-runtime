import QtQuick

Item {
    QtObject { id: obj; property string name: "a"; property int count: 2; signal ping(); function fn() {} }

    Component.onCompleted: {
        console.log(Object.keys(obj))
        console.log(Object.getOwnPropertyNames(obj))
        Qt.quit()
    }
}
