import QtQuick

// Who is being told of an item's place or size isn't told again when it changes that itself, and that is no loop.
Item {
    Item { id: it }
    component Reader: QtObject {
        required property string name
        property var seen: it[name]
        property bool on: false
        property int times: 0
        onSeenChanged: if (on && ++times < 3) it[name]++
        function go() {
            on = true;
            it[name] = 10;
            console.log(name, seen, it[name], times);
            it[name] = 20;
            console.log(name, seen, it[name], times);
        }
    }
    Repeater {
        id: all
        model: ["x", "y", "width", "height", "z", "implicitWidth", "implicitHeight", "scale", "rotation", "baselineOffset"]
        Item {
            required property string modelData
            property Reader reader: Reader { name: modelData }
        }
    }
    // Two that lead to one another through different properties are a loop still.
    Item { id: two }
    QtObject { id: a; property real w: two.width; onWChanged: if (w > 0 && w < 9) two.height = w + 1 }
    QtObject { id: b; property real h: two.height; onHChanged: if (h > 0 && h < 9) two.width = h + 1 }
    // Of these alone a binding stays when they are written while being told of what it gave, and goes with any other write.
    property int source: 1
    property int other: 1
    component Once: Item { property bool done; property int k }
    component Named: Once { property alias place: inner.x; property alias size: inner.width; Item { id: inner } }
    Component { id: kept; Named { x: source; y: source; z: source; width: source; height: source; rotation: source; implicitWidth: source; baselineOffset: source; k: source; place: source; size: source; objectName: source } }
    function written(o, name, how) {
        const seen = [];
        o[name + "Changed"].connect(() => {
            if (o.done) return;
            o.done = true;
            if (how === "nested") source = 7;
            o[name] = how === "same" ? o[name] : 9;
            if (how === "twice") o[name] = 11;
            seen.push(o[name]);
        });
        for (const n of [2, 3, 1]) { source = n; seen.push(o[name]) }
        return seen;
    }
    Once { id: called; x: source; function f() { if (x < 5) x = 5 } onXChanged: f() }
    Once { id: around; x: source; onXChanged: k++; onKChanged: if (!done && x > 1) { done = true; x = 9 } }
    Once { id: target; x: source; Connections { target: target; function onXChanged() { if (target.x === 2) target.x = 9 } } }
    Once { id: beside; x: source; onXChanged: if (x === 2) width = 5; onWidthChanged: x = 9 }
    // Within another such binding, by a plain write and later it goes.
    Once { id: crossed; x: source; width: other; onXChanged: if (x === 2) other = 2; onWidthChanged: if (width === 2) x = 9 }
    Once { id: later; x: source; onXChanged: if (x === 2) Qt.callLater(() => { x = 9 }) }
    Once { id: plain; x: source; onXChanged: if (x === 15) x = 20 }
    function places() { return [called, around, target, beside, crossed, later, plain].map(o => o.x) }

    Component.onCompleted: {
        for (let i = 0; i < all.count; ++i)
            all.itemAt(i).reader.go();
        two.width = 1;
        console.log(a.w, two.width, b.h, two.height);
        const names = ["x", "y", "width", "height", "objectName", "place", "size", "z", "rotation", "implicitWidth", "baselineOffset", "k"];
        for (const name of names) { const all = []; for (const how of ["other", "same", "twice", "nested"]) if (how !== "nested" || !["place", "size"].includes(name)) { source = 1; all.push(written(kept.createObject(this), name, how)) } console.log(name, JSON.stringify(all)) }
        source = 2; console.log(places());
        source = 3; console.log(places()); plain.x = 15; source = 8; console.log(places());
        Qt.callLater(() => { source = 2; Qt.callLater(() => { source = 4; console.log(places()); Qt.quit() }) });
    }
}
