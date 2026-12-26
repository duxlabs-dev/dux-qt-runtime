import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: [].concat(...[0, 1, 2, 3].map(i => {
        const at = "wheel " + (i * 50 + 10) + " 10 ";
        return ["call part" + i, at + "0 120", "wait 160", at + "0 0 0 0 begin", at + "0 -24 0 -2 update", at + "-12 -24 -1 -2 update", at + "-12 0 -1 0 update", at + "0 0 0 0 end", "wait 20"];
    }))
    function part0() { console.log("# blocks") }
    function part1() { console.log("# blocks, not accepted") }
    function part2() { console.log("# doesn't block") }
    function part3() { console.log("# doesn't block, accepted") }
    function tell(who, e) { console.log(who, e.angleDelta.x, e.angleDelta.y, e.phase, e.accepted) }

    component Within: WheelHandler { acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad }
    MouseArea { anchors.fill: parent; onWheel: e => tell("area", e) }
    Item {
        anchors.fill: parent
        Within { onWheel: e => tell("behind", e); blocking: false }
        Item { width: 50; height: 50; Within { onWheel: e => tell("handler", e) } }
        Item { x: 50; width: 50; height: 50; Within { onWheel: e => { tell("handler", e); e.accepted = false } } }
        Item { x: 100; width: 50; height: 50; Within { blocking: false; onWheel: e => tell("handler", e) } }
        Item { x: 150; width: 50; height: 50; Within { blocking: false; onWheel: e => { tell("handler", e); e.accepted = true } } }
    }
}
