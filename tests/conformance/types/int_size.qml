import QtQuick
import QtQuick.Controls
Item { id: r
 component I: Image { property string n; Component.onCompleted: console.log(n, sourceSize, sourceSize.width, sourceSize.height, typeof sourceSize) }
 I { n: "i"; sourceSize: Qt.size(1.5, 2.5) }
 I { id: j; n: "j"; sourceSize.width: 1 }
 I { n: "k"; sourceSize.width: 3; sourceSize.height: 4 }
 I { n: "l"; sourceSize: "3x4" }
 I { n: "m"; sourceSize: Qt.size(-1.5, -2.5) }
 I { n: "n" ; sourceSize { width: 5; height: 6 } }
 I { n: "o" ; readonly property real w: 7.4; sourceSize: Qt.size(w, w * 1.1) }
 I { n: "p" ; property real w: 7.4; sourceSize.width: w; sourceSize.height: w * 1.1; Component.onCompleted: { w = 9.9; console.log(sourceSize) } }
 BorderImage { id: b; Component.onCompleted: console.log(sourceSize) }
 Button { id: bt; icon.width: 3; Component.onCompleted: console.log(icon.width) }
 property size p: Qt.size(1.5, 3.5); property var v
 function t(s, f) { try { console.log(s, f()) } catch (e) { console.log(s, e.message) } }
 Component.onCompleted: {
   t("whole", () => { j.sourceSize = Qt.size(4.5, 5.4); return j.sourceSize });
   t("var", () => { r.v = j.sourceSize; r.v.width = 9.7; return [r.v, j.sourceSize] });
   t("back", () => { j.sourceSize = r.v; return j.sourceSize });
   t("real", () => { r.p = j.sourceSize; return r.p });
   t("member int", () => { j.sourceSize.width = 7; return j.sourceSize });
   t("member real", () => { j.sourceSize.width = 7.6; return j.sourceSize });
   t("member real 2", () => { j.sourceSize.height = 7.2; return j.sourceSize });
   t("member str", () => { j.sourceSize.height = "8"; return j.sourceSize });
   t("eq", () => j.sourceSize == Qt.size(j.sourceSize.width, j.sourceSize.height));
   t("undefined", () => { j.sourceSize = undefined; return j.sourceSize });
   t("keys", () => Object.keys(j.sourceSize));
   t("str", () => { j.sourceSize = "7x8"; return j.sourceSize });
   Qt.quit() } }
