// Properties that `undefined` puts back, and those that refuse it.
import QtQuick
import QtQuick.Controls.Basic
Item { id: top; width: 300; height: 300
 Rectangle { id: r } MouseArea { id: m; drag.target: r } ComboBox { id: c; editable: true; model: ["a", "b"] } Label { id: other } Button { id: b; text: "x" }
 DialogButtonBox { id: d } Drawer { id: dr } Menu { id: me } Page { id: pg; header: Label { text: "h" } } Pane { id: pa; Item { implicitWidth: 33; implicitHeight: 22 } } Popup { id: po } ScrollBar { id: s } Dial { id: di } GroupBox { id: gb; title: "x" }
 function t(o, n, v) { const s = () => { const x = o[n]; if (n === "font") return x.bold + " " + (x.family === other.font.family) + " " + (x.pixelSize === other.font.pixelSize); return x === top ? "top" : x === r ? "r" : x === b ? "b" : "" + x }; const a = s(); let e = ""; o[n] = v; const mid = s(); try { o[n] = undefined } catch (x) { e = "" + x } console.log(n, a, mid, s(), e) }
 Component.onCompleted: {
  t(r, "color", "red"); t(r, "color", undefined); t(r, "gradient", Gradient.NightFade); t(m.drag, "target", b); t(c, "down", true); t(c, "editText", "q"); t(b, "font", Qt.font({ family: "Demo", pixelSize: 33 }));
  t(d, "alignment", Qt.AlignRight); t(dr, "dragMargin", 3); t(pg, "title", "tt"); t(pa, "contentWidth", 4); t(pa, "contentHeight", 5); t(po, "margins", 4); t(po, "parent", r); t(po, "closePolicy", 0); t(s, "interactive", false); t(b, "down", true); t(b, "opacity", 0.5); t(r, "radius", 4); t(r, "topLeftRadius", 5); t(di, "font", Qt.font({ family: "Demo" })); t(b, "padding", 5)
  Qt.quit() }
}
