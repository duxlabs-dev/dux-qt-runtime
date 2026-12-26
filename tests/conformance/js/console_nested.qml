import QtQuick

Item {
    Component.onCompleted: {
        let obj = {x:1, y: [true, null]}
        console.log(obj, [obj, [1,2], "ok", null, undefined])
        console.log(JSON.stringify(obj))
        Qt.quit()
    }
}
