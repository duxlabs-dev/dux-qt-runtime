import QtQuick

Window {
    id: w
    visible: true
    width: 200
    height: 100
    SafeArea.additionalMargins.left: 30
    SafeArea.additionalMargins.top: 8

    property var steps: [
        () => outer.scale = 0.5, () => outer.rotation = 90, () => outer.transformOrigin = Item.TopLeft,
        () => { outer.scale = 1; outer.rotation = 0; }, () => shift.x = 9, () => shift.y = 3,
        () => outer.transform = [zoom], () => zoom.xScale = 2, () => outer.transform = [], () => inner.scale = 2,
        () => inner.x = 1, () => inner.scale = 1, () => inner.width = 41
    ]
    property int at: 0
    property var input: { let l = ["wait 50", "call show"]; for (const s of steps) l.push("call next", "wait 50"); return l; }

    function next() {
        const s = steps[at++];
        console.log(at);
        s();
        show();
    }
    function show() {
        for (const o of [outer, inner]) {
            const m = o.SafeArea.margins;
            console.log(" ", o.objectName, m.left, m.top, m.right, m.bottom);
        }
    }

    Item {
        id: outer
        objectName: "outer"
        width: 60
        height: 50
        transform: Translate { id: shift }
        SafeArea.onMarginsChanged: if (w.at) console.log("  outer changed")

        Item { id: inner; objectName: "inner"; width: 40; height: 40; SafeArea.onMarginsChanged: if (w.at) console.log("  inner changed") }
    }
    Scale { id: zoom }
}
