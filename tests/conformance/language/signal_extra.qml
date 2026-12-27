import QtQml

QtObject {
    signal ping(int value)
    signal empty()
    function fire() {
        ping(1, 2, 3)
        empty(1)
    }
    onPing: function(value) { console.log(value, arguments.length) }
    Component.onCompleted: {
        fire()
        Qt.quit()
    }
}
