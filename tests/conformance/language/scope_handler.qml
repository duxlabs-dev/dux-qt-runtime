import QtQuick

Item {
    property string token: "outer"
    Item {
        id: nested
        property string token: "inner"
        signal ping()
        onPing: console.log("nested", token)
    }
    Connections {
        target: nested
        function onPing() { console.log("connection", token) }
    }

    Component.onCompleted: {
        nested.ping()
        Qt.quit()
    }
}
