import QtQuick
Window { id: win; visible: true; width: 400; height: 200
  function r(n) { return Math.round(n * 10) / 10 }
  Timer { interval: 40; running: true; onTriggered: { let P = PathView; for (let setup of [[undefined, 2], [4, 2], [4, 0], [4, 1], [undefined, 0]]) { v.pathItemCount = setup[0]; v.highlightRangeMode = setup[1]; for (let mode of [P.Beginning, P.Center, P.End, P.Contain, P.SnapPosition]) for (let i of [setup[0] || setup[1] ? 0 : 1, 3, 9]) { v.offset = 2; v.positionViewAtIndex(i, mode); console.log(setup, mode, i, r(v.offset), v.currentIndex) } }
    v.pathItemCount = 4; v.highlightRangeMode = 2; v.offset = 0; for (let x of [5, 75, 100, 299]) console.log(x, v.indexAt(x, 50), v.itemAt(x, 50) ? v.itemAt(x, 50).objectName : null, v.indexAt(x, 20)); v.positionViewAtIndex(20, 0); v.positionViewAtIndex(-1, 0); console.log(r(v.offset)); Qt.quit() } }
  PathView { id: v; width: 300; height: 100; model: 10; highlightMoveDuration: 0; preferredHighlightBegin: 0.25; preferredHighlightEnd: 0.4
    path: Path { startX: 0; startY: 50; PathLine { x: 300; y: 50 } } delegate: Item { required property int index; objectName: "d" + index; width: 10; height: 20 } }
}
