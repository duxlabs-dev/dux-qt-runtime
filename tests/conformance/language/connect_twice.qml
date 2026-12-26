import QtQuick

Item {
    signal ping()
    function listener() { console.log("heard") }

    Component.onCompleted: {
        ping.connect(listener)
        ping.connect(listener)
        ping()
        console.log("disconnect")
        ping.disconnect(listener)
        ping()
        Qt.quit()
    }
}
