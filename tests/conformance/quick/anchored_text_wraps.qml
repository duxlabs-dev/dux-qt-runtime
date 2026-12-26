import QtQuick
Window { width: 400; height: 400; visible: true; id: rot
 component F: Rectangle { id: f; property string s: "0 selected · 0 B"; implicitWidth: l.implicitWidth + b.width + 20; height: 40
  property alias la: l
  Text { id: l; anchors.left: parent.left; anchors.leftMargin: 12; anchors.right: b.left; anchors.rightMargin: 4; anchors.verticalCenter: parent.verticalCenter; text: f.s; font.family: "Google Sans Flex"; font.pixelSize: 12; elide: Text.ElideRight; wrapMode: Text.WordWrap }
  Item { id: b; anchors.right: parent.right; anchors.rightMargin: 2; anchors.verticalCenter: parent.verticalCenter; implicitWidth: bs; implicitHeight: bs; property int bs: parent.height - 4 } }
 F { id: f }
 F { id: g; la.elide: Text.ElideNone }
 F { id: h; implicitWidth: 100 }
 function p(n) { console.log(n, f.la.y, g.la.y, h.la.y, f.la.width, g.la.width, h.la.width) }
 Component.onCompleted: p("c")
 Timer { interval: 200; running: true; onTriggered: { p(1); Qt.quit() } }
}
