import QtQuick
import QtQuick.Layouts
Window { width: 300; height: 200; visible: true
 component G: ColumnLayout { id: g; property var hs: []; spacing: 0; Repeater { model: g.hs; Rectangle { required property var modelData; implicitWidth: 10; implicitHeight: modelData } } }
 function r(hs, hh) { let s = ""; for (const h of hh) { const o = mk.createObject(this, { hs, height: h }); const c = o.children.filter(c => c.modelData !== undefined); s += h + ": " + c.map(c => c.y + "+" + c.height).join(" ") + "  "; o.destroy() } console.log(JSON.stringify(hs), s) }
 Component { id: mk; G { } }
 Component.onCompleted: { r([20, 0, 20], [100, 200, 43]); r([20, 20, 20], [100]); r([20, 10], [100]); r([20, 0], [100, 1000]); r([10, 0, 0], [100, 1000]); r([10, 1], [1000]); r([30, 1, 1], [1000]); r([0, 0], [100]); r([50, 25, 5], [160, 90, 800]); Qt.quit() }
}
