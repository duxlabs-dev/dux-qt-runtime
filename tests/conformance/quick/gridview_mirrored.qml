import QtQuick
Window { id: win; visible: true; width: 400; height: 300;
  property var all: []
  Component { id: c; GridView { id: v; height: 60; cellWidth: 30; cellHeight: 20; model: 10; delegate: Item { width: 30; height: 20 } } }
  function p(t, v) { console.log(t, v.width, v.contentX, v.contentY, v.contentWidth, v.contentHeight, v.originX, v.originY, v.itemAtIndex(0).x, v.itemAtIndex(1).x, v.itemAtIndex(1).y, v.contentItem.width) }
  Component.onCompleted: {
    for (let w of [95, 65, 90, 20]) all.push(c.createObject(contentItem, {width: w, layoutDirection: Qt.RightToLeft}))
    all.push(c.createObject(contentItem, {width: 95, height: 65, verticalLayoutDirection: GridView.BottomToTop}))
    all.push(c.createObject(contentItem, {width: 95, height: 65, flow: GridView.FlowTopToBottom, verticalLayoutDirection: GridView.BottomToTop}))
    all.push(c.createObject(contentItem, {width: 95, height: 65, flow: GridView.FlowTopToBottom, layoutDirection: Qt.RightToLeft}))
    all.forEach(v => p("made", v)) }
  Timer { interval: 60; running: true; onTriggered: { all.forEach(v => p("then", v)); all[0].width = 100; all[2].layoutDirection = Qt.LeftToRight; all[1].contentX = 0; all.forEach(v => p("now", v)) } }
  Timer { interval: 120; running: true; onTriggered: { all.forEach(v => p("later", v)); Qt.quit() } }
}
