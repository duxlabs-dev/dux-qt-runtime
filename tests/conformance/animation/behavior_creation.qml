import QtQuick

Item {
    id: root
    property int value: 1
    property bool use: false
    function trace(what, v) { console.log(what, v); return v }
    Behavior on value {
        enabled: root.trace("enabled", root.use)
        Component.onCompleted: console.log("behavior")
        NumberAnimation {
            duration: root.trace("duration", 0)
            Component.onCompleted: console.log("animation")
        }
    }
    onValueChanged: console.log("value", value)
    Component.onCompleted: {
        console.log("root")
        value = 2
        console.log("enable")
        use = true
        value = 3
        console.log("end", value)
        Qt.quit()
    }
}
