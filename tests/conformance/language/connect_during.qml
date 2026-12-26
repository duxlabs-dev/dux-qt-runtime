import QtQuick

Item {
    signal ping()
    function extra() { console.log("extra") }
    onPing: { console.log("direct"); ping.connect(extra) }

    Component.onCompleted: {
        ping()
        console.log("again")
        ping()
        Qt.quit()
    }
}
