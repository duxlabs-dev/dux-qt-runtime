import QtQuick

Item {
    function report(n) { console.log(n) }

    Component.onCompleted: {
        Qt.callLater(report, "first")
        Qt.callLater(() => report("arrow-a"))
        Qt.callLater(report, "last")
        Qt.callLater(() => report("arrow-b"))
        Qt.callLater(Qt.quit)
    }
}
