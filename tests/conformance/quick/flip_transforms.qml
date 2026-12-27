import QtQuick

Item {
    id: root; width: 300; height: 300
    Item {
        id: outer; width: 100; height: 100
        transform: Scale { id: outerScale }
        Flipable {
            id: f; width: 100; height: 100
            transform: [Scale { id: s }, Rotation { id: r; axis { x: 1; y: 0; z: 0 } }]
            onSideChanged: console.log("side", side)
        }
    }
    Component { id: thing; Item {} }
    function log(what) { console.log(what, f.side, f.front ? f.front.opacity + " " + f.front.enabled : "-", f.back ? f.back.opacity + " " + f.back.enabled : "-") }
    Component.onCompleted: {
        log("empty")
        s.xScale = -1; log("mirrored"); s.yScale = -1; log("both"); s.yScale = 1; log("one")
        f.front = thing.createObject(root); log("front"); f.back = thing.createObject(root); log("back")
        console.log(f.front.parent === f, f.children.length)
        const old = f.back
        f.back = thing.createObject(root); log("other back"); console.log(old.parent, old.opacity, f.children.length)
        s.xScale = 1; log("plain")
        f.scale = -1; log("scale"); f.scale = 1; f.rotation = 180; log("rotation"); f.rotation = 0
        r.angle = 90; log("90"); r.angle = 91; log("91"); r.angle = 270; log("270"); r.angle = 271; log("271"); r.angle = 0
        outerScale.xScale = -1; log("outer"); f.parent = root; log("moved"); f.parent = outer; log("moved back"); outerScale.xScale = 1; log("outer plain")
        f.transform = []; log("none")
        s.xScale = 0; log("flat")
        f.back.enabled = false; f.back.opacity = 0.5; log("own")
        Qt.quit()
    }
}
