import QtQuick
Window { id: win; visible: true; width: 300; height: 200
  property int n: 0
  function s() { console.log("s" + ++n, Math.round(v.contentY * 10) / 10, Math.round(v.contentX * 10) / 10, v.currentIndex, v.moving, v.flicking, v.verticalOvershoot) }
  property var input: ["press 50 90","move 50 80","move 50 68","move 50 60","move 50 52","move 50 44","release 50 44","wait 1500","call s"]
  ListView { id: v; width: 100; height: 100; model: 30; highlightMoveDuration: 0; delegate: Item { width: 100; height: 25 } onMovementStarted: console.log("ms"); onMovementEnded: console.log("me", contentY, currentIndex); onFlickStarted: console.log("fs"); onFlickEnded: console.log("fe"); onCurrentIndexChanged: console.log("ci", currentIndex); snapMode: ListView.SnapOneItem }
}
