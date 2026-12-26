import QtQuick
// Groups first, whether they are objects or values, then the values, each in the order they are written.
Item { id: top
 function f(n, v) { console.log(n); return v }
 property font pf
 property point pp
 property rect rr
 Text { font.pixelSize: f("a px", 3); text: f("a text", "x"); font.bold: f("a bold", true); wrapMode: f("a wrap", 0); font.family: f("a fam", "Demo") }
 Rectangle { border.width: f("b bw", 1); color: f("b color", "red"); anchors.margins: f("b am", 1); width: f("b w", 1); border.color: f("b bc", "red"); anchors.leftMargin: f("b alm", 1); height: f("b h", 1) }
 Text { text: f("c text", "x"); anchors.margins: f("c am", 1); font.pixelSize: f("c px", 3); layer.enabled: f("c layer", false); font.bold: f("c bold", true); anchors.topMargin: f("c atm", 1); width: f("c w", 3) }
 Text { font { pixelSize: f("d px", 3); bold: f("d bold", true) } width: f("d w", 3); layer.enabled: f("d layer", false); font.family: f("d fam", "Demo"); height: f("d h", 3) }
 Item { property font a; property point b; property int c: f("e c", 1); b.x: f("e bx", 1); a.bold: f("e bold", true); b.y: f("e by", 1); x: f("e x", 1); a.family: f("e fam", "Demo"); property int d: f("e d", 1) }
 Text { font.bold: true; text: f("g text", "x"); font.pixelSize: f("g px", 3); Keys.enabled: f("g keys", true); onTextChanged: {} }
 pf.bold: f("r bold", true); x: f("r x", 1); pp.x: f("r ppx", 1); rr.width: f("r rrw", 1); y: f("r y", 1)
 Component.onCompleted: Qt.quit() }
