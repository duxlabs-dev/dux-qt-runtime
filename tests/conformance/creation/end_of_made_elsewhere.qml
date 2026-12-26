import QtQuick
import "end_of_made_elsewhere"

// What was made of an object's components ends with that object, wherever it is, and says so only once.
Item {
    id: top
    QtObject { id: shared; property string host: "h" }
    Item { id: place }
    Component { id: makers; EndingMaker { con: shared } }
    property var steps: []
    Timer { id: next; interval: 20; onTriggered: { const f = steps.shift(); if (!f) return Qt.quit(); f(); start() } }
    Component.onCompleted: {
        let a = makers.createObject(top), b = makers.createObject(top), c = makers.createObject(top);
        const one = a.part.createObject(place, { name: "one" }), two = a.part.createObject(place, { name: "two" });
        const own = a.part.createObject(a, { name: "own" }), early = a.part.createObject(place, { name: "early" });
        const outer = b.deep.createObject(place), inner = outer.inner.createObject(place), alone = b.deep.createObject(place);
        const late = c.part.createObject(place, { name: "late" });
        late.Component.destruction.connect(() => console.log("  late connected"));
        steps = [
            () => { console.log("early"); early.destroy() },
            () => { console.log("maker a"); a.destroy() },
            () => { console.log("still there", one.name, two.name, one.seen); shared.host = "i"; console.log(one.seen) },
            () => { console.log("one, two"); one.destroy(); two.destroy() },
            () => { console.log("outer"); outer.destroy() },
            () => { console.log("inner"); inner.destroy() },
            () => { console.log("maker b"); b.destroy() },
            () => { console.log("alone"); alone.destroy() },
            () => { console.log("maker c"); c.destroy() },
            () => { console.log("place"); place.destroy() },
        ];
        next.start();
    }
}
