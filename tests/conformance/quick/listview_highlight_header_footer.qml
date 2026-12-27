import QtQuick
Window { id: win; width: 400; height: 300; visible: true
  property var steps: []; property int at: 0
  function geo(m) { let c = []; for (let i = 0; i < v.count; ++i) { let x = v.itemAtIndex(i); if (x) c.push(i + ":" + (x.objectName||"") + "@" + x.x + "," + x.y) } console.log(m, "n", v.count, "cur", v.currentIndex, v.currentItem ? v.currentItem.objectName : null, "pos", v.contentX, v.contentY, "size", v.contentWidth, v.contentHeight, "org", v.originX, v.originY, c.join(" ")) }
  Timer { interval: 60; running: true; repeat: true; onTriggered: { geo("then"); if (win.at < win.steps.length) { console.log("step", win.at); win.steps[win.at++](); geo("now") } else Qt.quit() } }

  ListView { id: v; width: 90; height: 60; cacheBuffer: 0; model: 30; highlightMoveDuration: 0; highlight: Item { objectName: "hl"; Component.onCompleted: console.log("hl made", width, height, parent === v.contentItem) }
    header: Item { objectName: "h"; width: 90; height: 12 } footer: Item { objectName: "f"; width: 90; height: 15 }
    delegate: Item { objectName: "d" + index; required property int index; width: 90; height: 20 }
    onHighlightItemChanged: console.log("hlitem", highlightItem ? highlightItem.objectName : null); onHeaderItemChanged: console.log("header", headerItem ? headerItem.objectName : null); onFooterItemChanged: console.log("footer", footerItem ? footerItem.objectName: null)
  }
  function hl() { let h = v.highlightItem; console.log("hl", h ? [h.objectName, h.x, h.y, h.width, h.height, h.z] : null, "h", v.headerItem && [v.headerItem.x, v.headerItem.y, v.headerItem.z], "f", v.footerItem && [v.footerItem.x, v.footerItem.y], "item z", v.itemAtIndex(v.currentIndex)?.z) }
  Component.onCompleted: { geo("start"); hl(); steps = [ hl, () => { v.currentIndex = 4; hl() }, () => { v.highlightFollowsCurrentItem = false; v.currentIndex = 6; hl() }, () => { hl(); v.highlight = null; hl() }, () => { v.header = null; hl() }, () => { v.headerPositioning = ListView.OverlayHeader; v.footerPositioning = ListView.OverlayFooter; hl() }, hl, () => v.positionViewAtEnd(), hl, () => { v.header = hh; v.positionViewAtIndex(10, ListView.Center) }, hl, () => { v.headerPositioning = ListView.PullBackHeader; v.contentY += 50 ; hl() }, hl, () => { v.contentY -= 5; hl() }, hl] }
  Component { id: hh; Item { objectName: "hh"; width: 90; height: 10 } }
}
