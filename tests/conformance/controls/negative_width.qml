import QtQuick
import QtQuick.Controls as T
Item { id: root; width: 400; height: 400; property real w: 0
 component Sl: T.Control { height: 40; implicitWidth: contentItem.implicitWidth; implicitHeight: contentItem.implicitHeight
   contentItem: Row { anchors.centerIn: parent; width: parent.width; Item { width: parent.width; height: 36 } } }
 component Pl: T.Control { height: 40; contentItem: Item { width: parent.width; implicitHeight: 5 } }
 component Bg: T.Control { height: 40; background: Item { implicitHeight: 5; implicitWidth: 7 } contentItem: Item { } }
 Sl { id: a; width: root.w - 116 }
 Sl { id: b; width: -116 }
 Pl { id: c; width: root.w - 116 }
 Pl { id: d; width: -116 }
 Bg { id: e; width: root.w - 116 }
 Item { id: hold; width: 0; Component { id: cc; Sl { width: parent ? parent.width - 116 : 0 } } Loader { id: ld; width: parent.width; sourceComponent: Item { width: parent.width; property alias s: ss; Sl { id: ss; width: parent.width - 116 } } } }
 function p(n, o){ const i = o.contentItem, k = i.children[0], g = o.background; console.log(n, o.width, o.height, o.implicitWidth, o.implicitHeight, "|", i.x, i.y, i.width, i.height, i.implicitWidth, i.implicitHeight, k ? "| " + k.x + " " + k.y+" "+k.width : "", g ? "| "+g.x+" "+g.width+" "+g.height: "") }
 function all(n){ console.log(n); p("a",a); p("b",b); p("c",c); p("d",d); p("e",e); p("l", ld.item.s); if (x_) p("x", x_) }
 property var x_: null
 Timer { interval: 100; running: true; onTriggered: { x_ = cc.createObject(hold); all(1); root.w = 200; hold.width = 200; all(2); root.w = 0; hold.width = 0; all(3) ; t2.start() } }
 Timer { id: t2; interval: 100; onTriggered: { all(4); Qt.quit() } }
}
