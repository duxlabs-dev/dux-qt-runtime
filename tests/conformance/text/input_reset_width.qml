import QtQuick

Item {
    TextInput {
        id: line
        width: 100
        height: 60
        text: "abc"
        antialiasing: true
        onWidthChanged: console.log("width", width === implicitWidth)
        onHeightChanged: console.log("height", height === implicitHeight)
    }

    Component.onCompleted: {
        line.width = undefined
        line.height = undefined
        Qt.quit()
    }
}
