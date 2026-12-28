import QtQuick
Window { width: 100; height: 100; visible: true
 ListModel { id: m; ListElement { n: "a" } ListElement { n: "b" } ListElement { n: "c" } }
 ListView { id: l; model: m; currentIndex: 1; delegate: Rectangle { required property int index; required property string n; objectName: n; height: 10; width: 5; Component.onCompleted: console.log("make", index, n) }
  highlight: Item { objectName: "hl"; Component.onCompleted: console.log("make hl") }
  onCurrentIndexChanged: console.log("index", currentIndex)
  onCurrentItemChanged: console.log("item", currentItem?.objectName)
  onHighlightItemChanged: console.log("hl", highlightItem?.objectName)
 }
 function say(w) { console.log(w, l.contentItem.children.map(c => c.objectName + "@" + c.y).join(" "), "n", l.count, l.contentHeight, l.contentY, "cur", l.currentIndex, l.currentItem?.objectName, l.highlightItem?.objectName) }
 property int at: 0
 property var todo: [
  () => {}, () => m.insert(0, { n: "z" }), () => m.remove(0), () => l.currentIndex = 2, () => m.append({ n: "y" }), () => l.currentIndex = 3, () => m.remove(3), () => l.width = 4, () => l.height = 15, () => { l.width = 0; l.height = 0 }, () => l.positionViewAtIndex(2, ListView.End), () => m.move(0, 1, 1), () => m.clear(), () => m.append({ n: "w" }), () => l.height = 20 ]
 Timer { interval: 60; running: true; repeat: true; onTriggered: { const f = todo.shift(); if (!f) { Qt.quit(); return } console.log("--", at++); say("before"); f(); say("after") } }
}
