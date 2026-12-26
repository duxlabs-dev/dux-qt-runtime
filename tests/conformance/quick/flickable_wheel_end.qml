import QtQuick

// Two fingers let go: content that a handler or a script scrolled goes to a whole pixel.
Window {
    visible: true
    width: 300
    height: 200
    property var input: [].concat(...["50 50", "150 50", "250 50"].map(at => ["wheel " + at + " 0 0 0 0 begin", "wheel " + at + " 0 -96 0 -12 update", "wheel " + at + " 0 -96 0 -12 update", "wait 40", "call show", "wheel " + at + " 0 0 0 0 end", "call show", "wheel " + at + " 0 0 0 0 end", "call show", "wait 200", "call show"]),
        "call place", "call show", "wheel 50 50 0 0 0 0 begin", "call show", "wheel 50 50 0 0 0 0 end", "call show", "wheel 150 50 0 0 0 0 end", "call show", "wheel 250 50 0 0 0 0 end", "call show")
    function show() { console.log(a.contentY.toFixed(2), b.contentY.toFixed(2), c.contentY.toFixed(2)) }
    function place() { a.contentY = 60.4; b.contentY = 60.4; c.contentY = 60.4 }
    Flickable {
        id: a
        width: 100; height: 150; contentHeight: 1000
        WheelHandler { acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad; onActiveChanged: console.log("active", active); onWheel: e => { console.log("wheel", e.phase, e.pixelDelta.y); a.contentY -= e.pixelDelta.y * 3.45; e.accepted = true } }
    }
    Flickable { id: b; x: 100; width: 100; height: 150; contentHeight: 1000 }
    ListView {
        id: c
        x: 200; width: 100; height: 150; model: 100
        delegate: Item { width: 60; height: 20 }
        WheelHandler { acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad; onWheel: e => { c.contentY -= e.pixelDelta.y * 3.45; e.accepted = true } }
    }
}
