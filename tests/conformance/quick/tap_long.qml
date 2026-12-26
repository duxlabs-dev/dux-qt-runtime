import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["press 10 10", "wait 150", "release", "press 10 10", "wait 20", "release"]
    TapHandler {
        longPressThreshold: 0.06
        onPressedChanged: console.log("pressed", pressed, timeHeld > 0.05)
        onLongPressed: console.log("long", pressed)
        onTapped: console.log("tapped")
    }
    Component.onCompleted: { const h = data[0]; console.log(h.parent === contentItem, h.target === contentItem, h.timeHeld, h.longPressThreshold, h.dragThreshold, h.margin, h.gesturePolicy, h.grabPermissions, h.acceptedButtons, h.acceptedModifiers === Qt.KeyboardModifierMask, h.point.position) }
}
