import QtQuick
Window {
    visible: true; width: 400; height: 200
    property var input: ["wait 30"]
    PinchArea { id: a; Rectangle { id: kid }
      onEnabledChanged: console.log("enabledChanged", enabled)
      pinch.onTargetChanged: console.log("target"); pinch.onMinimumScaleChanged: console.log("minScale"); pinch.onMaximumXChanged: console.log("maxX"); pinch.onDragAxisChanged: console.log("axis") }
    function dump(o) { for (let k in o) { let v = o[k]; if (typeof v != "function") console.log(k, v === null ? "null" : String(v).replace(/0x[0-9a-f]+/, "")) } }
    Component.onCompleted: {
        dump(a.pinch)
        for (let k in a.pinch) if (typeof a.pinch[k] == "function") console.log("fn", k)
        a.pinch.target = kid; a.pinch.minimumScale = 1; a.pinch.minimumScale = 0.5; a.pinch.maximumX = 5; a.pinch.dragAxis = Pinch.XAndYAxis; a.pinch.target = undefined; console.log(a.pinch.target)
        a.enabled = false; console.log(a.enabled, Pinch.NoDrag, Pinch.XAxis, Pinch.YAxis, Pinch.XAndYAxis, Pinch.XandYAxis)
        console.log(a.pinch, kid.enabled, a.childrenRect)
        try { a.pinch = null } catch (e) { console.log(e) }
        try { a.pinch.active = true } catch (e) { console.log(e) }
        try { a.pinch.dragAxis = 7; console.log(a.pinch.dragAxis) } catch (e) { console.log(e) }
    }
}
