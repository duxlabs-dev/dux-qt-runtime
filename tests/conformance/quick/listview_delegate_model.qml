import QtQuick
import QtQml.Models
Window { id: win; width: 400; height: 300; visible: true
  property var steps: []; property int at: 0; property Item held
  function geo(m) { let c = []; for (let i = 0; i < v.count; ++i) { let x = v.itemAtIndex(i); if (x) c.push(i + ":" + (x.objectName||"") + "@" + x.x + "," + x.y) } console.log(m, "n", v.count, "cur", v.currentIndex, v.currentItem ? v.currentItem.objectName : null, "pos", v.contentX, v.contentY, "size", v.contentWidth, v.contentHeight, "org", v.originX, v.originY, c.join(" ")) }
  // A step waits for the frame that shows the one before, not for a time: rows are placed for a frame.
  onFrameSwapped: next.start()
  Timer { id: next; interval: 60; onTriggered: { geo("then"); if (win.at < win.steps.length) { console.log("step", win.at); win.steps[win.at++](); geo("now"); win.update() } else Qt.quit() } }
  ListModel { id: m; Component.onCompleted: { for (let i = 0; i < 6; ++i) append({v: i}) } }
  DelegateModel { id: dm; model: m; delegate: Item { id: d; objectName: "d" + v; required property int index; required property int v; width: 30; height: 20; ListView.delayRemove: v == 1; Component.onCompleted: { console.log("made", index); if (v == 1) win.held = d } ListView.onRemove: console.log("remove", index, ListView.delayRemove) } }
  ListView { id: v; width: 90; height: 60; model: dm; highlightMoveDuration: 0; header: Item { width: 90; height: 10 } }
  Component.onCompleted: { steps = [ () => m.remove(1), () => { held.ListView.delayRemove = false }, () => {}, () => dm.items.move(0, 3), () => v.currentIndex = 4, () => v.currentIndex = 0, () => v.currentIndex = 1, () => v.header = null, () => v.delegate = null, () => dm.model = 3 ] }
}
