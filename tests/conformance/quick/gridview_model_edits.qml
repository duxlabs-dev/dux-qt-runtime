import QtQuick
import QtQml.Models
Window { id: win; width: 400; height: 300; visible: true
  property var steps: []; property int at: 0
  function geo(m) { let c = []; for (let i = 0; i < v.count; ++i) { let x = v.itemAtIndex(i); if (x) c.push(i + ":" + (x.objectName||"") + "@" + x.x + "," + x.y) } console.log(m, "n", v.count, "cur", v.currentIndex, v.currentItem ? v.currentItem.objectName : null, "pos", v.contentX, v.contentY, "size", v.contentWidth, v.contentHeight, "org", v.originX, v.originY, c.join(" ")) }
  Timer { interval: 60; running: true; repeat: true; onTriggered: { geo("then"); if (win.at < win.steps.length) { console.log("step", win.at); win.steps[win.at++](); geo("now") } else Qt.quit() } }
  ListModel { id: m; Component.onCompleted: { for (let i = 0; i < 20; ++i) append({v: i}) } }
  GridView { id: v; width: 90; height: 40; cellWidth: 30; cellHeight: 20; cacheBuffer: 0; model: m; highlightMoveDuration: 0
   delegate: Item { objectName: "d" + v; required property int index; required property int v; width: 30; height: 20; } }
  Component.onCompleted: { steps = [ () => m.insert(0, {v: 100}), () => v.currentIndex = 12, () => m.insert(0, [{v: 7},{v: 8}]), () => m.remove(5), () => m.remove(12), () => m.move(9, 13, 1), () => m.remove(0, 7), () => v.moveCurrentIndexDown(), () => v.moveCurrentIndexLeft(), () => v.moveCurrentIndexUp(), () => v.moveCurrentIndexUp(), () => v.moveCurrentIndexUp(), () => v.moveCurrentIndexLeft() ] }
}
