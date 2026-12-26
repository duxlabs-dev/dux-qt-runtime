import QtQml

QtObject {
    signal ping()
    function first() {
        console.log("first")
        ping.disconnect(second)
    }
    function second() { console.log("second") }
    Component.onCompleted: {
        ping.connect(first)
        ping.connect(second)
        ping()
        Qt.quit()
    }
}
