import QtQuick
import QtQuick.Controls.Material
Window { id: root; width: 300; height: 400; visible: true
  function hints(i, out) { for (const c of i.children) { if (c.text !== undefined && c.color !== undefined && c.verticalAlignment !== undefined) out.push(c.text + " " + c.color); hints(c, out) } return out }
  function show(w) { for (const f of [a, b, c, d, e, g]) console.log(w, f.placeholderTextColor, f.activeFocus, hints(f, []).join("|")) }
  Column {
  TextField { id: a; placeholderText: "a" }
  TextField { id: b; placeholderText: "b"; placeholderTextColor: "blue" }
  TextArea { id: c; placeholderText: "c" }
  TextArea { id: d; placeholderText: "d"; placeholderTextColor: "blue" }
  TextField { id: e; placeholderText: "e"; enabled: false; focus: true }
  TextField { id: g; placeholderText: "g"; Material.accent: "green"; Material.containerStyle: Material.Filled }
  }
  property int n: 0
  Timer { interval: 60; repeat: true; running: true; onTriggered: { const l = [a, b, c, d, g]; if (n) show(n); if (n == l.length) Qt.quit(); else l[n++].forceActiveFocus() } }
}
