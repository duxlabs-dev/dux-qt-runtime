import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
Window { width: 400; height: 400; visible: true; id: win; Item { id: root }
 Component { id: c; Item { property alias col: cc; property alias rl: rr; property alias tx: tt; property alias gg: g; property alias pn: pp; property alias tn: ttn
   Column { id: cc; Rectangle { width: 5; height: 7 } Rectangle { width: 5; height: 7 } }
   Flow { id: g; Rectangle { width: 5; height: 7 } Rectangle { width: 5; height: 7 } }
   RowLayout { id: rr; Rectangle { implicitWidth: 5; implicitHeight: 7 } Rectangle { implicitWidth: 5; implicitHeight: 7 } }
   Text { id: tt; font.family: "Google Sans Flex"; font.pixelSize: 14; text: "Hello" } Text { id: ttn; font.family: "Google Sans Flex"; font.pixelSize: 14; text: "Hello"; elide: Text.ElideRight; width: 30 }
   Pane { id: pp; Column { Rectangle { width: 5; height: 7 } } } } }
 function p(n, o) { console.log(n, o.col.width, o.col.height, o.col.children[1].y, "|", o.gg.width, o.gg.height, o.gg.children[1].x, "|", o.rl.width, o.rl.height, o.rl.children[1].x, "|", o.tx.width, o.tx.height, "|", o.tn.height, o.tn.lineCount, "|", o.pn.width, o.pn.height, o.pn.contentItem.width, "|", o.Window.window !== null) }
 property var a; property var b
 function change(o) { o.col.children[0].height = 20; o.gg.children[0].width = 20; o.rl.children[0].implicitWidth = 20; o.tx.text = "Hello there"; o.tn.width = 10; o.tn.text = "Hi hi"; o.pn.contentItem.children[0].children[0].width = 50 }
 Timer { interval: 100; running: true; onTriggered: { a = c.createObject(null); b = c.createObject(root); p("a", a); p("b", b); change(a); change(b); p("a", a); p("b", b); t2.start() } }
 Timer { id: t2; interval: 100; onTriggered: { p("a", a); p("b", b); a.parent = root; b.parent = null; change(b); p("a", a); p("b", b); t3.start() } }
 Timer { id: t3; interval: 100; onTriggered: { p("a", a); p("b", b); a.parent = null; a.col.children[0].height = 40; p("a", a); a.parent = root; p("a", a); t4.start() } }
 Timer { id: t4; interval: 100; onTriggered: { p("a", a); Qt.quit() } }
}
