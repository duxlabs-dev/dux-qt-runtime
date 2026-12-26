import QtQuick
Item { id: r; width: 300; height: 200
  GridView { id: a; cellWidth: 0; cellHeight: 0; model: 3; delegate: Item { } onCellWidthChanged: console.log("a cw", cellWidth)
    Item { id: ai; width: a.cellWidth - 36; Component.onCompleted: console.log("ai", width, a.cellWidth, a.cellHeight, parent === a, parent === a.contentItem) } }
  GridView { id: b; cellWidth: Math.floor(width / 3); cellHeight: -4; onCellWidthChanged: console.log("b cw", cellWidth); onCellHeightChanged: console.log("b ch", cellHeight)
    Item { width: b.cellWidth - 36; Component.onCompleted: console.log("bi", width, b.cellWidth, b.cellHeight) } }
  Component.onCompleted: { b.width = 90; console.log(b.cellWidth); b.width = 0; console.log(b.cellWidth); a.cellWidth = -3; console.log(a.cellWidth); a.cellWidth = 7; a.cellWidth = 0; console.log(a.cellWidth); a.cellHeight = 0; console.log(a.cellHeight); Qt.quit() } }
