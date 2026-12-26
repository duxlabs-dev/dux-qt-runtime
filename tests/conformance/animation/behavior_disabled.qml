import QtQuick

Item {
    Behavior on x { id: behavior; enabled: false; NumberAnimation { duration: 50 } }

    Component.onCompleted: {
        x = 80
        console.log(x, behavior.targetValue, behavior.enabled)
        Qt.quit()
    }
}
