import QtQuick

Item {
    width: 40
    x: width / 2
    NumberAnimation on x { id: n; from: 2; to: 50; running: false }
    Component.onCompleted: {
        n.start()
        n.complete()
        console.log(x)
        width = 90
        console.log(x)
        Qt.quit()
    }
}
