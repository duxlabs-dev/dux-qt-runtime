import QtQuick

Item {
    property int seed: 4

    Component.onCompleted: {
        console.log("start")
        let obj = Qt.createQmlObject('import QtQuick; Item { width: seed; Component.onCompleted: console.log("done", width) }', this, "Dynamic.qml")
        seed++
        console.log("end", obj.width)
        Qt.quit()
    }
}
