import QtQuick
import "create_component"

Item {
    property int n: 3
    Component.onCompleted: {
        let type = Qt.createComponent("create_component/Part.qml")
        console.log(type.status, type.progress)
        let obj = type.createObject(this)
        console.log(obj.result)
        n++
        console.log(obj.result)
        Qt.quit()
    }
}
