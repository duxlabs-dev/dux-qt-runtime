import QtQuick
Window { visible: true; width: 300; height: 200
 property var input: [ "wheel 10 10 0 120", "wait 150", "wheel 60 10 0 120", "wheel 60 10 0 -120", "wheel 60 10 0 60", "call r", "wait 150"]
function r() { console.log(b.scale.toFixed(4), b.x.toFixed(3), b.y.toFixed(3)) }
 Item { width: 50; height: 50; WheelHandler { onWheel: e => console.log("a", e.inverted, rotation, e.angleDelta.y, e.phase, e.device.type) } }
 Rectangle { id: b; x: 50; width: 50; height: 50; onScaleChanged: console.log("scale", scale.toFixed(4)); WheelHandler { property: "scale" } }
}
