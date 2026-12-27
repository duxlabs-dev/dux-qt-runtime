import QtQuick
Window { width: 100; height: 100; visible: true
 component P: Rectangle { height: 10; width: 5; Component.onCompleted: console.log("made", objectName, parent.children.length, ListView.view) }
 ListView { id: a; width: 100; height: 100; header: P { objectName: "h" } footer: P { objectName: "f" } delegate: P { objectName: "d" } model: 1
  onHeaderItemChanged: console.log("H", contentItem.children.length); onFooterItemChanged: console.log("F", contentItem.children.length); Component.onCompleted: console.log("done", n(this)) }
 GridView { id: g; width: 100; height: 100; header: P { objectName: "gh" } footer: P { objectName: "gf" } delegate: P { objectName: "gd" } model: 1
  onHeaderItemChanged: console.log("H", contentItem.children.length); onFooterItemChanged: console.log("F", contentItem.children.length); Component.onCompleted: console.log("done", n(this)) }
 ListView { id: b; width: 100; height: 100; header: Item { objectName: "h" } footer: Item { objectName: "f" }
  onHeaderItemChanged: console.log("H", contentItem.children.length); onFooterItemChanged: console.log("F", contentItem.children.length); Component.onCompleted: console.log("done", n(this)) }
 ListView { width: 100; height: 100; verticalLayoutDirection: ListView.BottomToTop; header: P { objectName: "uh" } footer: P { objectName: "uf" } onHeaderItemChanged: console.log("uH"); onFooterItemChanged: console.log("uF") }
 function n(l) { return l.contentItem.children.map(c => c.objectName + c.z).join(" ") }
 Timer { interval: 100; running: true; onTriggered: { a.orientation = ListView.Horizontal; console.log(n(a)); console.log(n(g)); console.log(n(b)); g.flow = GridView.FlowTopToBottom; console.log(n(g)); Qt.quit() } }
}
