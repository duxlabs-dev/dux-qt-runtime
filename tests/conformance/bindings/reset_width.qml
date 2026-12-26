import QtQuick

Item {
    implicitWidth: 10
    width: 25

    Component.onCompleted: {
        console.log(width)
        width = undefined
        console.log(width)
        implicitWidth = 12
        console.log(width)
        Qt.quit()
    }
}
