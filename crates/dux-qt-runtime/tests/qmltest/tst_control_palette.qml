import QtQuick
import QtQuick.Controls.Basic
import QtTest
Item { id: root; width: 200; height: 200
 Button { id: b } Label { id: l } Popup { id: p } TextField { id: f } ToolTip { id: t } Text { id: x } TextInput { id: i } TextEdit { id: e }
 Item { id: off; enabled: false; Button { id: b2 } Label { id: l2 } TextField { id: f2 } TextArea { id: a2 } CheckBox { id: c2 } Text { id: x2 } }
 TestCase { name: "P"; when: windowShown
  readonly property var roles: ["window","windowText","base","alternateBase","toolTipBase","toolTipText","placeholderText","text","button","buttonText","brightText","light","midlight","dark","mid","shadow","highlight","accent","highlightedText","link","linkVisited"]
  function all(n, p) { const r = []; for (const k of roles) r.push(k + " " + String(p[k])); console.log(n, r.join(" ")) }
  function test_a() { for (const g of ["active", "inactive", "disabled"]) all("button " + g, b.palette[g]); all("label", l.palette); all("tip", t.palette); all("text", x.palette); for (const g of ["active", "disabled"]) all("text " + g, x.palette[g]);  all("off button", b2.palette); all("off text", x2.palette)
   console.log("label", l.color, l2.color, l.linkColor, l2.linkColor); console.log("field", f.color, f2.color, f.selectionColor, f2.selectionColor, f.selectedTextColor, f2.selectedTextColor, f.placeholderTextColor, f2.placeholderTextColor); console.log("area", a2.color, a2.selectionColor, a2.selectedTextColor, a2.placeholderTextColor); console.log("text", x.color, x2.color) ; console.log("plain", i.color, i.selectionColor, e.selectionColor) } } }
