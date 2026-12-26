import QtQuick
Window { id: win; visible: true; width: 300; height: 200
  property int n: 0
  function s() { console.log("s" + ++n, Math.round(v.contentY * 10) / 10, Math.round(v.contentX * 10) / 10, v.currentIndex, v.moving, v.flicking, v.verticalOvershoot) }
  property var input: ["press 50 90","move 50 80","move 50 68","move 50 60","move 50 52","move 50 44","release 50 44","wait 1500","call s"]
  GridView { id: v; width: 100; height: 100; cellWidth: 50; cellHeight: 30; model: 40; highlightMoveDuration: 0; delegate: Item { } onMovementEnded: console.log("me", contentY, currentIndex); onCurrentIndexChanged: console.log("ci", currentIndex); highlightRangeMode: GridView.StrictlyEnforceRange; preferredHighlightEnd: 30 }
}
