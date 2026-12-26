import QtQuick

Item {
    function fail() { throw new RangeError("outside") }

    Component.onCompleted: {
        Qt.callLater(Qt.quit)
        fail()
    }
}
