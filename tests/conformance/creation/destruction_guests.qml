import QtQuick

// Objects made elsewhere end after the instance that owns them, the newest first.
Item {
    id: tip
    property var made
    component Told: Item { property string name; Component.onDestruction: console.log("told", name) }
    Component { id: holder; Item { Told { name: "in1" } Told { name: "in2" } Loader { sourceComponent: Told { name: "loaded" } } } }
    Component { id: quiet; Item { property QtObject o: QtObject { Component.onDestruction: console.log("o") } Item { Told { name: "deep" } } } }
    Component { id: inner; Told {} }
    property int n: 0
    function step(n) {
        console.log("step", n)
        switch (n) {
        case 0: made = holder.createObject(tip); inner.createObject(made, { name: "a" }); inner.createObject(made, { name: "b" }); quiet.createObject(made); break
        case 1: made.destroy(); break
        case 2: made = quiet.createObject(tip); { const x = inner.createObject(made, { name: "x" }), y = inner.createObject(x, { name: "y" }), z = inner.createObject(made, { name: "z" }); inner.createObject(x, { name: "y2" }) } break
        case 3: made.destroy(); break
        case 6: made = inner.createObject(tip, { name: "outer" }); { const x = inner.createObject(tip, { name: "moved" }), y = inner.createObject(tip, { name: "moved2" }); y.parent = made; x.parent = made } break
        case 7: made.destroy(); break
        case 8: Qt.quit()
        }
    }
    Timer { interval: 60; repeat: true; running: true; onTriggered: tip.step(tip.n++) }
}
