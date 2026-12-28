import QtQuick
Window { id: win; visible: true; width: 300; height: 200
  property int n: 0
  function s() { console.log("s" + ++n, Math.round(v.contentY * 10) / 10, Math.round(v.contentX * 10) / 10, v.currentIndex, v.moving, v.flicking, v.verticalOvershoot) }
  property var input: ["press 50 90","move 50 80","move 50 68","move 50 50","after 200","move 50 48","after 200","release 50 48","wait 700","call s","press 50 50","move 50 62","move 50 70","after 200","release 50 70","wait 700","call s","wheel 50 50 0 -120","wait 1000","call s"]
  ListView { id: v; width: 100; height: 100; model: 30; highlightMoveDuration: 0; delegate: Item { width: 100; height: 25 } onMovementStarted: console.log("ms"); onMovementEnded: console.log("me", contentY, currentIndex); onFlickStarted: console.log("fs"); onFlickEnded: console.log("fe"); onCurrentIndexChanged: console.log("ci", currentIndex); highlightRangeMode: ListView.StrictlyEnforceRange; preferredHighlightBegin: 25; preferredHighlightEnd: 50 }
}
