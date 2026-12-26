import QtQuick
Window { id: root; visible: true; width: 400; height: 300
  function r(n) { return Math.round(n * 10) / 10 }
  function s(m) { let c = []; for (let k of v.children) if (k.objectName) c.push(k.objectName + "@" + r(k.x) + "," + r(k.y)); console.log(m, c.join(" "), r(v.width), r(v.height), "|", p.running, a.running, mv.running) }
  function names(l) { let c = []; for (let i of l) c.push(i.objectName); return c.join("+") }
  function log(k, t) { console.log(k, t.index, t.item ? t.item.objectName : null, t.destination.x, t.destination.y, "[" + t.targetIndexes + "]", names(t.targetItems)) }
  ListModel { id: m; ListElement { n: "a" } ListElement { n: "b" } ListElement { n: "c" } }
  Component { id: d; Rectangle { y: 7; required property string n; objectName: n; width: 20; height: 10 } }
  Row { id: v; property int columns; spacing: 5
    onPositioningComplete: root.s("complete")
    populate: Transition { id: p; onRunningChanged: console.log("p", running); SequentialAnimation { ScriptAction { script: root.log("populate", p.ViewTransition) } NumberAnimation { properties: "x,y"; from: 100; duration: 60 } } }
    add: Transition { id: a; onRunningChanged: console.log("a", running); SequentialAnimation { ScriptAction { script: root.log("add", a.ViewTransition) } NumberAnimation { property: "x"; from: 200; duration: 60 } } }
    move: Transition { id: mv; onRunningChanged: console.log("mv", running); SequentialAnimation { ScriptAction { script: root.log("move", mv.ViewTransition) } NumberAnimation { properties: "x,y"; duration: 60 } } }
    Repeater { id: rep; model: m; delegate: d } }
  property var steps: [ () => m.append({ n: "d" }), () => m.insert(0, { n: "e" }), () => m.remove(1), () => m.move(0, 2, 1), () => rep.itemAt(1).visible = false, () => rep.itemAt(1).visible = true, () => v.spacing = 7, () => rep.itemAt(0).width = 30, () => v.columns = 2, () => { v.spacing = 0; v.forceLayout(); console.log("forced") }, () => v.leftPadding = 3, () => a.enabled = false, () => m.append({ n: "f" }), () => { v.move = null; v.add = null; m.insert(0, { n: "g" }) } ]
  property int at: 0
  Component.onCompleted: s("start")
  Timer { interval: 150; running: true; repeat: true; onTriggered: { root.s("then"); if (at == steps.length) { Qt.quit(); return } console.log("step", at); steps[at++]() } }
}
