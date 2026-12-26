import QtQuick
Window { id: win; width: 100; height: 100; visible: true
 Component { id: lcm; ListView { property ListModel m: ListModel { } property int k: 30; width: 100; height: 100; model: m; cacheBuffer: 0; delegate: Item { width: 100; height: 25 }
  onContentYChanged: console.log("  y", contentY); onContentHeightChanged: console.log("  h", contentHeight)
  function fill() { for (let i = 0; i < k; i++) m.append({ n: i }) } } }
 property var a; property var b; property var c; property var d
 function say(s, v) { console.log(s, v.contentY, v.contentHeight, v.count) }
 Timer { interval: 100; running: true; onTriggered: {
  a = lcm.createObject(win.contentItem); a.fill(); say("a filled", a); a.contentY = 250; say("a set", a); a.forceLayout(); say("a laid", a)
  b = lcm.createObject(win.contentItem); b.fill(); b.contentY = 250; say("b set", b)
  c = lcm.createObject(win.contentItem); c.fill(); c.forceLayout(); c.contentY = 250; c.fill(); say("c set", c); c.forceLayout(); say("c laid", c)
  d = lcm.createObject(win.contentItem); d.fill(); d.forceLayout(); d.m.remove(0, 5); d.contentY = 250; say("d set", d); d.forceLayout(); say("d laid", d); two.start() } }
 Timer { id: two; interval: 200; onTriggered: { say("a", a); say("b", b); b.m.append({ n: 1 }); b.contentY = 600; say("b set", b); say("c", c); three.start() } }
 Timer { id: three; interval: 200; onTriggered: { say("b", b); Qt.quit() } }
}
