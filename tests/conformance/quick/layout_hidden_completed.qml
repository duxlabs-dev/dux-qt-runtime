import QtQuick
import QtQuick.Layouts
Window { id: root; width: 300; height: 600; visible: true
 component Card: Item { id: card; property string s; property bool pick: s !== ""; width: 264; height: 30; property alias b: badge
  RowLayout { anchors.fill: parent; spacing: 8
   Rectangle { implicitWidth: 18; implicitHeight: 18 }
   Item { Layout.fillWidth: true; implicitHeight: 5; implicitWidth: 5 }
   Rectangle { id: badge; width: 12 + 10 * card.s.length; height: 20; visible: card.pick } } }
 Column {
  Card { id: atOnce; s: "a" }
  Card { id: completed }
  Card { id: later }
  Card { id: posted }
  Item { width: 264; height: 30; visible: false; id: hid; Card { id: hiddenAtOnce; s: "a" } Card { id: hiddenCompleted } Card { id: hiddenLater } Card { id: hiddenNever } }
 }
 property var all: ({ atOnce, completed, posted, later, hiddenAtOnce, hiddenCompleted, hiddenLater, hiddenNever })
 function tell(w) { console.log(w, Object.keys(all).map(k => k + " " + all[k].b.x + "/" + all[k].b.width).join(", ")) }
 Component.onCompleted: { completed.s = "a"; hiddenCompleted.s = "a"; tell("completed"); Qt.callLater(() => { posted.s = "a"; tell("posted") }) }
 property var steps: [() => { later.s = "a"; hiddenLater.s = "a" }, () => { all.atOnce.s = completed.s = posted.s = later.s = hiddenAtOnce.s = hiddenCompleted.s = hiddenLater.s = "aaa" }, () => { hid.visible = true }, () => { }]
 property bool stepped: true
 onFrameSwapped: if (stepped) { stepped = false; tell("frame"); pause.start() }
 Timer { id: pause; interval: 50; onTriggered: { const s = root.steps.shift(); if (!s) return Qt.quit(); s(); root.stepped = true; root.update() } }
}
