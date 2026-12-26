import QtQuick

Window {
    width: 200; height: 100; visible: true
    property var input: [
        "wheel 30 20 120 0", "wheel 31 20 0 -120", "wheel 32 20 20 -30",
        "wheel 33 20 20 -30 3 -5 ctrl inverted update", "wheel 34 20 0 0 4 5 update",
        "wheel 35 20 0 40 4 5", "wheel 36 20 -20 40 0 6",
        "wheel 37 20 -20 40 4 6 begin", "wheel 38 20 -20 40 4 6 end",
        "wheel 130 20 -20 40", "wheel 140 20 30 -60 0 0"
    ]
    MouseArea {
        anchors.fill: parent
        onWheel: e => {
            console.log(e.x, e.y, e.angleDelta.x, e.angleDelta.y, e.pixelDelta.x, e.pixelDelta.y, e.modifiers, e.inverted, e.phase, e.accepted)
            e.accepted = e.x >= 100
        }
    }
}
