import QtQuick
Window { id: win; width: 100; height: 100; visible: true
 property int made: 0
 Component { id: lcm; ListView { property ListModel m: ListModel { } width: 100; height: 100; model: m; cacheBuffer: 0; delegate: Item { required property int index; width: 100; height: 25; Component.onCompleted: win.made++ }
  function fill(k) { for (let i = 0; i < k; i++) m.append({ n: i }) } } }
 Component { id: gcm; GridView { property ListModel m: ListModel { } width: 100; height: 100; model: m; cacheBuffer: 0; cellWidth: 50; cellHeight: 25; delegate: Item { required property int index; width: 50; height: 25; Component.onCompleted: win.made++ }
  function fill(k) { for (let i = 0; i < k; i++) m.append({ n: i }) } } }
 function rows(v) { return v.contentItem.children.filter(c => c.index !== undefined).map(c => c.index + "@" + c.y).sort((a, b) => parseInt(a) - parseInt(b)).join(" ") }
 function say(s, v) { console.log(s, v.contentY, v.contentHeight, v.originY, "made", made, rows(v)); made = 0 }
 Timer { interval: 100; running: true; onTriggered: { for (const c of [lcm, gcm]) for (const cur of [-1, 0]) for (const y of [90, 650]) {
  const v = c.createObject(win.contentItem, { currentIndex: cur }); v.fill(60); v.contentY = y; v.forceLayout(); say("y " + y, v)
  v.m.clear(); v.forceLayout(); v.fill(60); v.contentY = y; v.forceLayout(); say("again", v); v.visible = false }
  Qt.quit() } }
}
