import QtQuick
Window {
    visible: true; width: 200; height: 200
    property var input: ["press 10 10", "release 10 10", "press 110 10", "move 115 10", "release 110 10", "touch press 0 10 10", "wait 30", "touch release 0 10 10", "wait 30", "touch press 0 110 10", "wait 30", "touch release 0 110 10", "wait 30"]
    Item { width: 100; height: 100; TapHandler { id: t; objectName: "tap"; onPressedChanged: if (pressed) dump(point.device); onGrabChanged: (tr, p) => console.log("handler", tr) } }
    MouseArea { x: 100; width: 100; height: 100; objectName: "area" }
    Connections { id: c; target: null; function onGrabChanged(g, tr, e, p) { console.log("device", g.objectName, tr, p.id, p.state, p.scenePosition) } }
    function dump(o) {
        console.log(o.type, o.capabilities, o.seatName === "", o.pointerType, o.uniqueId.numericId, t.point.uniqueId.numericId, o.maximumTouchPoints)
        if (o.type == PointerDevice.Mouse) console.log(o.name, o.systemId, o.maximumPoints, o.buttonCount)
        c.target = o
    }
    Component.onCompleted: {
        console.log(["Generic","Finger","Pen","Eraser","Cursor","Palm","AllPointerTypes"].map(k => k + "=" + PointerDevice[k]).join(" "),
            ["Unknown","Mouse","TouchScreen","TouchPad","Puck","Stylus","Airbrush","Keyboard","AllDevices"].map(k => k + "=" + PointerDevice[k] + InputDevice[k]).join(" "))
        console.log(["GrabPassive","UngrabPassive","CancelGrabPassive","OverrideGrabPassive","GrabExclusive","UngrabExclusive","CancelGrabExclusive"].map(k => k + "=" + PointerDevice[k]).join(" "), InputDevice.PixelScroll)
        t.setAcceptedButtons(3); t.setAcceptedDevices(3); t.setAcceptedPointerTypes(19); t.setAcceptedModifiers(0)
        console.log(t.acceptedButtons, t.acceptedDevices, t.acceptedPointerTypes, t.acceptedModifiers)
        t.grabPermissionChanged.connect(() => console.log("permission", t.grabPermissions)); t.grabPermissions = 3
    }
}
