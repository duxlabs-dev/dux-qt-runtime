import QtQuick

Item {
    id: root
    property int source: 2
    property alias w: child.width
    property alias v: child.value
    onWChanged: console.log("w", w)
    onVChanged: console.log("v", v)
    Item {
        id: child
        width: root.source
        property int value: 2
        onWidthChanged: console.log("width", width)
        onValueChanged: console.log("value", value)
    }
    Component.onCompleted: {
        source++
        child.width = 4
        child.value = 4
        w = 5
        v = 5
        Qt.quit()
    }
}
