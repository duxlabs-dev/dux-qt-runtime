import QtQuick

Item {
    id: root
    signal pulse(int n)
    Item {
        id: child
        Component.onCompleted: {
            console.log("child")
            root.pulse(2)
        }
    }
    Connections {
        id: listener
        target: root
        function onPulse(n) { console.log("pulse", n) }
    }
    Component.onCompleted: {
        console.log("root")
        child.Component.completed.connect(function() { console.log("connected") })
        pulse(1)
        listener.enabled = false
        pulse(9)
        listener.enabled = true
        Qt.callLater(Qt.quit)
    }
}
