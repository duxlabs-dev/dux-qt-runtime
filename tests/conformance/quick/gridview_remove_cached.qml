import QtQuick
Window { id: win; width: 100; height: 100; visible: true
 Component { id: gcm; GridView { property ListModel m: ListModel { } width: 100; height: 100; model: m; cellWidth: 50; cellHeight: 25; currentIndex: cur; property int cur: -1; delegate: Item { required property int index; width: 50; height: 25 }
  property var act; property string t
  function say() { return t + " " + contentY + "/" + originY + " " + contentItem.children.filter(c => c.index >= 0).map(c => c.index).sort((a, b) => a - b).join(",") }
  Component.onCompleted: { for (let i = 0; i < 60; i++) m.append({ n: i }) } } }
 property var all: []
 Timer { interval: 40; running: true; onTriggered: { for (const k of [1, 2, 5, 10, 11, 20, 30, 50]) {
   const v = gcm.createObject(win.contentItem, { cacheBuffer: 320, cur: 0, t: "320 0 " + k }); v.forceLayout(); v.contentY = 650; v.forceLayout(); v.act = () => { v.m.remove(60 - k, k); v.forceLayout() }; all.push(v) } go.start() } }
 Timer { id: go; interval: 700; onTriggered: { const before = all.map(v => v.say()); all.forEach((v, i) => { v.act(); console.log(before[i], "->", v.say()) }); Qt.quit() } }
}
