import QtQuick
import QtQml.Models
Window { id: win; width: 400; height: 300; visible: true
  property var steps: []; property int at: 0
  function geo(m) { let c = []; for (let i = 0; i < v.count; ++i) { let x = v.itemAtIndex(i); if (x) c.push(i + ":" + (x.objectName||"") + "@" + x.x + "," + x.y) } console.log(m, "n", v.count, "cur", v.currentIndex, v.currentItem ? v.currentItem.objectName : null, "pos", v.contentX, v.contentY, "size", v.contentWidth, v.contentHeight, "org", v.originX, v.originY, c.join(" ")) }
  Timer { interval: 150; running: true; repeat: true; onTriggered: { geo("then"); if (win.at < win.steps.length) { console.log("step", win.at); win.steps[win.at++](); geo("now") } else Qt.quit() } }
  ListModel { id: m; Component.onCompleted: { for (let i = 0; i < 5; ++i) append({v: i}) } }
  component T: Transition { id: t; property string n; SequentialAnimation { ScriptAction { script: console.log(t.n, t.ViewTransition.index, t.ViewTransition.item.objectName, t.ViewTransition.destination, t.ViewTransition.targetIndexes, t.ViewTransition.targetItems.length, t.ViewTransition.item.y) } NumberAnimation { properties: "x,y"; duration: 20 } ScriptAction { script: console.log("end", t.n) } } }
  ListView { id: v; width: 90; height: 100; cacheBuffer: 0; model: m; highlightMoveDuration: 0
   populate: T { n: "populate" } add: T { n: "add" } remove: T { n: "remove" } move: T { n: "move" } displaced: T { n: "displaced" }
   delegate: Item { objectName: "d" + v; required property int index; required property int v; width: 30; height: 20; Component.onDestruction: console.log("gone", objectName); ListView.onAdd: console.log("add", index); ListView.onRemove: console.log("remove", index) } }
  Component.onCompleted: { steps = [ () => m.insert(1, {v: 100}), () => {}, () => m.remove(1), () => {}, () => m.move(0, 3, 1), () => {}, () => v.removeDisplaced = null, () => m.remove(0, 2), () => {}, () => m.append({v: 50}), () => m.clear(), () => {} ] }
}
