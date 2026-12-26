import QtQuick

Item {
    property var obj: ({ n: 1 })
    property int result: obj.n

    Component.onCompleted: {
        obj.n = 2
        console.log(result, obj.n)
        obj = obj
        console.log(result)
        obj = {n: 4}
        console.log(result)
        Qt.quit()
    }
}
