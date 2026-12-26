import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["wheel 10 10 0 120", "wheel 10 60 0 -120", "wheel 110 10 120 0 shift", "wheel 110 60 0 60 0 12 inverted update"]
    MouseArea {
        width: 200; height: 100
        onWheel: w => console.log("under", w.x, w.y, w.angleDelta.x, w.angleDelta.y, w.pixelDelta.x, w.pixelDelta.y, w.buttons, w.modifiers, w.inverted, w.accepted, w.phase)
    }
    MouseArea {
        width: 200; height: 50; objectName: "no handler"
    }
    MouseArea {
        y: 50; width: 100; height: 50
        onWheel: w => { console.log("over", w.x, w.y, w.angleDelta.y, w.accepted); w.accepted = false }
    }
}
