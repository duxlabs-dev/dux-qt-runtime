import QtQuick
Window { id: win; width: 100; height: 100; visible: true
 Component { id: lcm; ListView { property ListModel m: ListModel { } width: 100; height: 100; model: m; cacheBuffer: 0; delegate: Item { required property int index; width: 100; height: 25 }
  Component.onCompleted: { for (let i = 0; i < 30; i++) m.append({ n: i }) } } }
 function rows(v) { return v.contentItem.children.filter(c => c.index !== undefined).map(c => c.index + "@" + (c.x ? c.x + "," : "") + c.y + (c.visible ? "" : "h")).sort((a, b) => parseInt(a) - parseInt(b)).join(" ") }
 function say(s, v) { console.log("  " + s + ":", v.contentY + "/" + v.contentHeight + "/" + v.originY, "[" + rows(v) + "]", v.atYBeginning, v.atYEnd, v.currentIndex) }
 readonly property var acts: ({
  add: (v, n) => { for (let i = 0; i < n; i++) v.m.append({ n: i }) }, addFirst: (v, n) => { for (let i = 0; i < n; i++) v.m.insert(0, { n: i }) },
  last: (v, n) => v.m.remove(v.m.count - n, n), first: (v, n) => v.m.remove(0, n), keepFirst: (v, n) => v.m.remove(n, v.m.count - n),
  at: (v, n, k) => v.m.remove(n, k), y: (v, n) => { v.contentY = n }, clear: v => v.m.clear(), cur: (v, n) => { v.currentIndex = n }, bounds: v => v.returnToBounds(), pos: (v, n) => v.positionViewAtIndex(n, 0), beg: v => v.positionViewAtBeginning(), end: v => v.positionViewAtEnd() })
 property var tales: [
  "y 650,last 10,y 700,y 600", "y 650,last 10,bounds,y 0", "y 650,last 10,cur 3,cur 0", "y 650,last 10,pos 5,beg,end", "y 650,last 10,first 1,first 1", "y 650,last 10,addFirst 2,add 5",
  "y 650,last 28", "y 300,keepFirst 1,add 5,y 50", "y 300,keepFirst 12,first 1", "y 300,at 11 10,at 0 3", "y 300,at 13 17,y 100,first 1", "y 300,at 5 20", "y 300,clear,add 30", "y 500,last 5,last 5,last 5",
  "cur 29,last 10", "cur 29,last 28", "cur 15,at 10 10", "cur 15,y 300,at 10 10" ]
 property int n: 0
 property int k: 0
 property var v: null
 property var steps: []
 Timer { interval: 15; running: true; repeat: true; onTriggered: {
  if (v && k < steps.length) { const s = steps[k++].split(" "); acts[s[0]](v, Number(s[1]), Number(s[2])); v.forceLayout(); say(s.join(" "), v); return }
  if (v) { say("later", v); v.destroy(); v = null }
  if (n === tales.length) { Qt.quit(); return }
  steps = tales[n++].split(","); k = 0; console.log("-- " + steps); v = lcm.createObject(win.contentItem); v.forceLayout() } }
 }
