import QtQuick

// Who hears of an alias first: what handles it, or the bindings that read it.
Item {
    id: root

    property alias connected: first.value
    property alias handled: second.value
    readonly property string fromConnected: root.connected === "" ? "none" : root.connected
    readonly property string connectedLength: [fromConnected, fromConnected.length].join("/")
    readonly property string fromHandled: root.handled === "" ? "none" : root.handled
    readonly property string handledLength: [fromHandled, fromHandled.length].join("/")

    onHandledChanged: console.log("handled", root.handled, root.handledLength)

    QtObject {
        id: first
        property string value: ""
        onValueChanged: console.log("first", first.value, root.connectedLength)
    }

    QtObject {
        id: second
        property string value: ""
    }

    Connections {
        target: root
        function onConnectedChanged() {
            console.log("connected", root.connected, root.connectedLength);
        }
    }

    Component.onCompleted: {
        for (const word of ["one", "three", ""]) {
            root.connected = word;
            root.handled = word;
            first.value = word + "!";
            second.value = word + "!";
        }
        Qt.callLater(Qt.quit);
    }
}
