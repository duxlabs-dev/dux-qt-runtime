import QtQuick
Window { id: win; visible: true; width: 200; height: 200
  property var input: { let a = []; for (let i = 0; i < 4; ++i) a.push("key F1", "key Down", "key Right", "key Down", "key Left", "key Up", "key Up", "key Up", "key Up", "key F2", "key Up", "key Left", "key F3", "key Down", "key Right"); return a }
  property int n: -1
  property var all: [v, h, g, w]
  property Item it: null
  Item { id: outer; focus: true; anchors.fill: parent
  Keys.onPressed: e => {
    if (e.key == Qt.Key_F1) { it = all[++n]; it.forceActiveFocus(); console.log("view", n, it.activeFocus, it.currentItem.activeFocus, it.currentItem.focus) }
    else if (e.key == Qt.Key_F2) { it.keyNavigationWraps = true; it.currentIndex = 0; console.log("wraps") }
    else if (e.key == Qt.Key_F3) { it.keyNavigationEnabled = false; console.log("off") }
    else console.log("outer", e.key) }
  Keys.onReleased: e => console.log("up", it.currentIndex, win.activeFocusItem === it.currentItem)
  ListView { id: v; width: 90; height: 60; model: 5; highlightMoveDuration: 0; delegate: Item { width: 30; height: 20 } }
  ListView { id: h; width: 90; height: 60; model: 5; orientation: ListView.Horizontal; layoutDirection: Qt.RightToLeft; highlightMoveDuration: 0; delegate: Item { width: 30; height: 20 } }
  GridView { id: g; width: 90; height: 60; cellWidth: 30; cellHeight: 20; model: 8; highlightMoveDuration: 0; delegate: Item { width: 30; height: 20 } }
  GridView { id: w; width: 90; height: 60; cellWidth: 30; cellHeight: 20; model: 8; flow: GridView.FlowTopToBottom; layoutDirection: Qt.RightToLeft; highlightMoveDuration: 0; delegate: Item { width: 30; height: 20 } } }
}
