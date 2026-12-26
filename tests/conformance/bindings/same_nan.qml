import QtQuick

Item {
    property real n: 1
    onNChanged: console.log("notify", n)

    Component.onCompleted: {
        n = NaN
        n = NaN
        n = -0
        n = 0
        Qt.quit()
    }
}
