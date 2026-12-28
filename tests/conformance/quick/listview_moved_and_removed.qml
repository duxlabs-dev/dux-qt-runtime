import QtQuick
Window { id: win; width: 100; height: 100; visible: true
 // Whether a row that moves and goes in one go hears of its removal.
 component L: ListView { id: v; property string t; property ListModel m: ListModel { } width: 100; height: 100; model: m; cacheBuffer: 0
  delegate: Item { required property int index; required property int n; width: 100; height: 25; ListView.onRemove: console.log("  remove", v.t, n); ListView.onAdd: console.log("  add", v.t, n); Component.onDestruction: console.log("  end", v.t, n) }
  Component.onCompleted: { for (let i = 0; i < 6; i++) m.append({ n: i }) } }
 L { id: a; t: "a" }
 L { id: b; t: "b"; remove: Transition { NumberAnimation { property: "x"; to: 50; duration: 30 } } }
 property var all: [a, b]
 property var steps: [ ["move 1 0, clear", m => { m.move(1, 0, 1); m.clear() }], ["fill", m => { for (let i = 0; i < 6; i++) m.append({ n: 10 + i }) }], ["move 1 0, remove 0", m => { m.move(1, 0, 1); m.remove(0) }], ["move 0 2, remove 0", m => { m.move(0, 2, 1); m.remove(0) }], ["move 0 2, remove 2", m => { m.move(0, 2, 1); m.remove(2) }], ["remove 0, move 1 0", m => { m.remove(0); m.move(1, 0, 1) }], ["move 0 1 2, remove 1", m => { m.append({ n: 20 }); m.append({ n: 21 }); m.move(0, 1, 2); m.remove(1) }], ["insert 0, remove 0", m => { m.insert(0, { n: 30 }); m.remove(0) }], ["insert 0, move 0 1", m => { m.insert(0, { n: 31 }); m.move(0, 1, 1) }] ]
 property int n: 0
 Timer { interval: 100; running: true; repeat: true; onTriggered: { if (n === steps.length) { Qt.quit(); return } const s = steps[n++]; console.log("-- " + s[0]); for (const v of all) { s[1](v.m); v.forceLayout() } } }
}
