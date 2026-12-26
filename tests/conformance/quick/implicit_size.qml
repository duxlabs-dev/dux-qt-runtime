import QtQuick

Item {
    implicitWidth: 80; implicitHeight: 40

    Component.onCompleted: {
        console.log(width, height)
        width = 99
        implicitWidth = 20
        implicitHeight += 2
        console.log(width, height, implicitWidth)
        width = undefined
        console.log(width)
        Qt.quit()
    }
}
