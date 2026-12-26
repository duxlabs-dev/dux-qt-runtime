import QtQuick
import "delegate_context"

Item {
    Repeater {
        model: ["alpha","beta"]
        Part {}
    }
    Component.onCompleted: Qt.quit()
}
