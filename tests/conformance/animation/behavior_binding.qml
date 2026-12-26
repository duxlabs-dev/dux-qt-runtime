import QtQuick

Item {
    property int n: 5
    x: n * 2
    Behavior on x { NumberAnimation { duration: 0 } }

    Component.onCompleted: {
        console.log(x)
        n = 12
        console.log(x)
        n++
        console.log(x)
        Qt.quit()
    }
}
