import QtQuick
Item { Canvas { id: a } Canvas { id: b; width: 20; height: 0 } Canvas { id: c; width: 20.5; height: 10 } Canvas { id: d; canvasSize: Qt.size(0, 5) }
 Component.onCompleted: { for (const x of [a, b, c, d]) console.log(x.canvasSize, x.tileSize, x.canvasWindow); a.width = 30; console.log(a.canvasSize, a.canvasWindow); a.height = 4; console.log(a.canvasSize, a.canvasWindow); a.width = 0; console.log(a.canvasSize, a.canvasWindow); Qt.quit() } }
