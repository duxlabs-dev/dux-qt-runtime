import QtQuick

Item {
    Behavior on opacity {
        SequentialAnimation {
            NumberAnimation { to: 0.2; duration: 0 }
            ScriptAction { script: console.log("middle", opacity) }
            NumberAnimation { duration: 0 }
        }
    }
    Component.onCompleted: {
        opacity = 0.6
        console.log("end", opacity)
        Qt.quit()
    }
}
