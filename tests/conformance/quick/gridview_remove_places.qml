import QtQuick
Window { id: win; width: 150; height: 100; visible: true
 Component { id: gcm; GridView { property ListModel m: ListModel { } width: 150; height: 100; model: m; cacheBuffer: 0; cellWidth: 50; cellHeight: 25; currentIndex: -1; delegate: Item { required property int index; width: 50; height: 25 }
  Component.onCompleted: { for (let i = 0; i < 60; i++) m.append({ n: i }) } } }
 Timer { interval: 40; running: true; onTriggered: {
  for (const y of [300, 310]) for (const cols of [2, 3, 1]) for (let a = 5; a < 45; a += 4) { let s = ""; for (let k = 1; k < 30; k += k < 12 ? 1 : 3) {
   const v = gcm.createObject(win.contentItem, { width: cols * 50 }); v.forceLayout(); v.contentY = y; v.forceLayout(); if (a + k > 60) break; v.m.remove(a, k); v.forceLayout(); s += " " + (v.originY / 25) + (v.contentY !== y ? "(" + v.contentY + ")" : ""); v.destroy() }
   console.log(y, cols, a, ":", s) }
  Qt.quit() } }
}
