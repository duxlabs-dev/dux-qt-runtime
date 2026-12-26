import QtQuick

Item {
    id: root
    property alias w: child.width
    property alias v: child.value
    onWChanged: console.log("w", w)
    onVChanged: console.log("v", v)
    Item {
        id: child
        width: 2
        property int value: 2
        onWidthChanged: console.log("width", width)
        onValueChanged: console.log("value", value)
    }
    Component.onCompleted: {
        child.width = 4
        child.value = 4
        w = 5
        v = 5
        Qt.quit()
    }
}
