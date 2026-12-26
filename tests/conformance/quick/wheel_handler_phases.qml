import QtQuick

// Fingers that rest on a touchpad keep a WheelHandler active. A wheel's turn times out.
Window {
    id: win
    width: 200; height: 200; visible: true
    property var input: [
        "wheel 50 50 0 0 0 0 begin",
        "key F5",
        "wheel 50 50 0 30 0 10 update",
        "key F5",
        "wait 300",
        "key F5",
        "wheel 50 50 0 30 0 10 update",
        "wheel 50 50 20 0 5 0 update",
        "wheel 50 50 0 0 0 0 end",
        "key F5",
        "wait 300",
        "wheel 50 50 0 30 0 10 begin",
        "wheel 50 50 0 0 0 0 end",
        "key F5",
        "wheel 50 50 0 30 0 10 update",
        "wheel 50 50 0 0 0 0 end",
        "wheel 50 50 0 30 0 10 momentum",
        "key F5",
        "wait 300",
        "key F5",
        "wheel 50 50 0 0 0 0 end",
        "key F5",
        "wheel 50 50 0 120",
        "key F5",
        "wait 300",
        "key F5",
        "wheel 50 50 0 0 0 10 update",
        "key F5",
        "wheel 50 50 0 0 0 0 end",
        "key F6"]
    WheelHandler {
        id: turns
        acceptedDevices: PointerDevice.AllDevices
        onActiveChanged: console.log("active", active)
        onWheel: e => console.log("wheel", e.angleDelta, e.pixelDelta, e.phase, rotation)
    }
    Shortcut { sequences: ["F5"]; onActivated: console.log("now", turns.active, turns.rotation) }
    Shortcut { sequences: ["F6"]; onActivated: Qt.quit() }
}
