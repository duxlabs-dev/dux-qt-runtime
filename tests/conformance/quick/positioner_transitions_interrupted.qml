import QtQuick
Window { id: root; visible: true; width: 400; height: 300
  function r(n) { return Math.round(n * 10) / 10 }
  function s(m) { console.log(m, r(v.width), p.running, mv.running) }
  function names(l) { let c = []; for (let i of l) c.push(i.objectName); return c.join("+") }
  function log(k, t) { console.log(k, t.index, t.item ? t.item.objectName : null, t.destination.x, t.destination.y, "[" + t.targetIndexes + "]", names(t.targetItems)) }
  ListModel { id: m; ListElement { n: "a" } ListElement { n: "b" } ListElement { n: "c" } }
  Component { id: d; Rectangle { required property string n; objectName: n; width: 20; height: 10 } }
  Grid { id: v; columns: 3; spacing: 5
    onPositioningComplete: root.s("complete")
    populate: Transition { id: p; SequentialAnimation { ScriptAction { script: root.log("populate", p.ViewTransition) } NumberAnimation { properties: "x,y"; from: 100; duration: 350 } } }
    add: Transition { id: a; SequentialAnimation { ScriptAction { script: root.log("add", a.ViewTransition) } NumberAnimation { property: "x"; from: 200; duration: 350 } } }
    move: Transition { id: mv; onRunningChanged: console.log("mv", running); SequentialAnimation { ScriptAction { script: root.log("move", mv.ViewTransition) } NumberAnimation { properties: "x,y"; duration: 350 } } }
    Repeater { id: rep; model: m; delegate: d } }
  property var steps: [ () => m.append({ n: "d" }), () => m.insert(0, { n: "e" }), () => m.insert(0, { n: "f" }), () => v.spacing = 9, () => m.remove(0), () => rep.itemAt(0).visible = false, () => rep.itemAt(0).visible = true, () => rep.itemAt(1).x = 77, () => v.x = 5, () => {}, () => m.clear() ]
  property int at: 0
  Component.onCompleted: s("start")
  Timer { interval: 100; running: true; repeat: true; onTriggered: { root.s("then"); if (at == steps.length) { Qt.quit(); return } console.log("step", at); steps[at++]() } }
}
