import QtQuick

Item {
    Item { id: a; signal ping(int n) }
    Item { id: b; signal ping(int n) }
    Connections {
        id: listener
        target: a
        function onPing(n) { console.log(n) }
    }

    Component.onCompleted: {
        a.ping(1)
        listener.target = b
        a.ping(2)
        b.ping(3)
        listener.enabled = false
        b.ping(4)
        listener.enabled = true
        b.ping(5)
        Qt.quit()
    }
}
