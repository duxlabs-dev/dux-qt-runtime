import QtQuick

Item {
    Behavior on x {
        SequentialAnimation {
            ScriptAction { script: console.log("before", x) }
            PropertyAction {}
            ScriptAction { script: { console.log("after", x); Qt.quit() } }
        }
    }

    Component.onCompleted: {
        x = 14
        console.log("returned", x)
    }
}
