import QtQuick

Item {
    signal ping(int n)
    function listener(n) { console.log("heard", n) }

    Component.onCompleted: {
        ping.connect(listener)
        ping(1)
        ping.disconnect(listener)
        ping(2)
        console.log("done")
        Qt.quit()
    }
}
