import QtQuick
Window { id: win; visible: true; width: 300; height: 200
  property var input: ["press 50 90","move 50 78","move 50 72","move 50 66","move 50 60","move 50 54","release 50 54","wait 1300"]
  GridView { id: v; width: 100; height: 100; cellWidth: 50; cellHeight: 30; model: 60; highlightMoveDuration: 0; delegate: Item { } onMovementEnded: console.log("me", contentY, currentIndex); snapMode: GridView.SnapToRow }
}
