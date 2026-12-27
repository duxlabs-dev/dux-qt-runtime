import QtQuick

Item {
    id: root
    signal ping()
    onPing: console.log("direct")
    Connections { target: root; function onPing() { console.log("a") } }
    Connections { target: root; function onPing() { console.log("b") } }

    Component.onCompleted: {
        ping.connect(() => console.log("last"))
        ping()
        Qt.quit()
    }
}
