import QtQuick

Item {
    MouseArea {
        hoverEnabled: true
        enabled: { console.log("enabled", !!later); return later.allowed }
    }
    QtObject {
        id: later
        property bool allowed: true
    }
    Component.onCompleted: Qt.quit()
}
