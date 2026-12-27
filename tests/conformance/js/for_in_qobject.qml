import QtQuick

Item {
    QtObject { id: obj; property int a: 2; signal ready(); function call() {} }

    Component.onCompleted: {
        for (let k in obj) console.log(k, typeof obj[k])
        Qt.quit()
    }
}
