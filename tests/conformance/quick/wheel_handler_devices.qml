import QtQuick

Window {
    visible: true; width: 150; height: 100
    property var input: [].concat(...[10, 60, 110].map(x => ["wheel " + x + " 10 0 120", "wait 160", "wheel " + x + " 10 0 0 0 0 begin", "wheel " + x + " 10 0 -24 0 -2 update", "wheel " + x + " 10 0 0 0 0 end", "wait 20"]))
    component Tells: WheelHandler { property string who; onWheel: e => console.log(who, e.angleDelta.y, e.pixelDelta.y, e.phase); onActiveChanged: console.log(who, "active", active) }
    Item { width: 50; height: 50; Tells { who: "default" } }
    Item { x: 50; width: 50; height: 50; Tells { who: "touchpad"; acceptedDevices: PointerDevice.TouchPad } }
    Item { x: 100; width: 50; height: 50; Tells { who: "both"; acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad } }
}
