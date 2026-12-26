import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["wheel 10 10 0 120", "wheel 10 10 0 -60", "wheel 10 10 120 0", "wait 160", "wheel 60 10 0 120", "wheel 110 10 120 0", "wheel 110 10 0 120", "wheel 160 10 0 120 ctrl", "wheel 160 10 0 120"]
    WheelHandler { onWheel: e => console.log("window", e.angleDelta.x, e.angleDelta.y, e.accepted) }
    Item { width: 50; height: 100
        WheelHandler { id: r; onWheel: e => console.log("wheel", e.x, e.y, e.angleDelta.x, e.angleDelta.y, e.accepted, rotation); onRotationChanged: console.log("rotation", rotation); onActiveChanged: console.log("active", active) } }
    Rectangle { id: box; x: 50; width: 50; height: 50; onYChanged: console.log("y", y); WheelHandler { property: "y"; rotationScale: 2 } }
    Item { x: 100; width: 50; height: 50; WheelHandler { orientation: Qt.Horizontal; onWheel: e => console.log("horizontal", e.angleDelta.x, e.angleDelta.y) } }
    Item { x: 150; width: 50; height: 50; WheelHandler { acceptedModifiers: Qt.ControlModifier; blocking: false; onWheel: e => { console.log("ctrl"); e.accepted = false } } }
}
