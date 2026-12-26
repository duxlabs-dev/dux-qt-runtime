import QtQuick

Item {
    function show(n) { console.log("later", n); Qt.quit() }

    Component.onCompleted: {
        Qt.callLater(show, 1)
        Qt.callLater(show, 2)
        Qt.callLater(show, 3)
        console.log("now")
    }
}
