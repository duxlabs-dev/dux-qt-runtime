import QtQuick

// The hovered item is hidden, disabled or taken away under a mouse that rests, and comes back.
Window {
    id: win
    visible: true; width: 200; height: 100
    property var input: {
        const steps = ["wait 50", "move 30 30", "move 31 30", "wait 50"]
        for (const how of ["hide", "show", "off", "on", "outerHide", "outerShow", "away", "back", "handlerOff", "handlerOn", "areaOff", "areaOn"])
            steps.push("call " + how, "call paint", "wait 100", "call paint", "wait 100", "call state")
        steps.push("call hide", "move 32 30", "wait 100", "call state", "call show", "move 33 30", "call state", "leave", "call state",
                   "move 30 30", "call off", "move 31 31", "call state", "move 150 80", "call state", "call on", "move 151 80", "call state")
        return steps
    }
    // Qt looks again at a frame.
    function paint() { flag.color = Qt.colorEqual(flag.color, "red") ? "blue" : "red" }
    // Qt tells those that are left in no order of its own.
    property var heard: []
    function state() {
        heard.sort().forEach(h => console.log("  " + h))
        heard = []
        console.log("  =", area.containsMouse, handler.hovered, outer.containsMouse, outerHandler.hovered, behind.containsMouse)
    }
    function hide() { console.log("hide"); inner.visible = false }
    function show() { console.log("show"); inner.visible = true }
    function off() { console.log("off"); inner.enabled = false }
    function on() { console.log("on"); inner.enabled = true }
    function outerHide() { console.log("outerHide"); outer.visible = false }
    function outerShow() { console.log("outerShow"); outer.visible = true }
    function away() { console.log("away"); inner.x = 60 }
    function back() { console.log("back"); inner.x = 10 }
    function handlerOff() { console.log("handlerOff"); handler.enabled = false }
    function handlerOn() { console.log("handlerOn"); handler.enabled = true }
    function areaOff() { console.log("areaOff"); area.hoverEnabled = false }
    function areaOn() { console.log("areaOn"); area.hoverEnabled = true }
    component Area: MouseArea {
        property string name
        hoverEnabled: true
        onEntered: win.heard.push(["entered", name].join(" "))
        onExited: win.heard.push(["exited", name].join(" "))
        onContainsMouseChanged: win.heard.push(["contains", name, containsMouse].join(" "))
    }
    Rectangle { id: flag; x: 180; width: 20; height: 20; color: "red" }
    Area { id: behind; name: "behind"; anchors.fill: parent }
    Area {
        id: outer
        name: "outer"; width: 100; height: 100
        HoverHandler { id: outerHandler; onHoveredChanged: win.heard.push("handler outer " + hovered) }
        Item {
            id: inner
            x: 10; y: 10; width: 40; height: 40
            HoverHandler { id: handler; onHoveredChanged: win.heard.push("handler inner " + hovered) }
            Area { id: area; name: "inner"; anchors.fill: parent }
        }
    }
}
