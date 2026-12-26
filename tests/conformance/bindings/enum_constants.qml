import QtQuick
Item { id: r
 property int a: Qt.LeftButton
 onAChanged: console.log("a", a)
 property int b: Qt.LeftButton
 onBChanged: { console.log("b", b) }
 property int c: 1
 onCChanged: console.log("c", c)
 property int d: Text.AlignRight
 onDChanged: console.log("d", d)
 property real e: Qt.LeftButton
 onEChanged: console.log("e", e)
 property int zz: Qt.NoButton
 onZzChanged: console.log("z", zz)
 property int f: { a = 3; return 5 }
 onFChanged: console.log("f", f)
 property var v: Qt.LeftButton
 onVChanged: console.log("v", v)
 property int g: Qt.LeftButton + 0
 onGChanged: console.log("g", g)
 property int h: Qt.LeftButton | Qt.RightButton
 onHChanged: console.log("h", h)
 property string s: Qt.LeftButton
 onSChanged: console.log("s", s)
 Timer { running: true; interval: 1; onTriggered: { console.log("end"); Qt.quit() } } }
