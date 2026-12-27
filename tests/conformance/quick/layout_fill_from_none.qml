import QtQuick
import QtQuick.Layouts
Window { width: 300; height: 200; visible: true
 component G: ColumnLayout { id: w1; property var hs: []; spacing: 0; Repeater { model: w1.hs; Rectangle { required property var modelData; implicitWidth: 10; implicitHeight: Math.abs(modelData[0]); Layout.fillHeight: modelData[1] > 0; Layout.maximumHeight: modelData[1] > 1 ? modelData[1] : -1; Layout.minimumHeight: modelData[2] ?? -1 } } }
 function r(hs, hh) { let s = ""; for (const h of hh) { const o = mk.createObject(this, { hs, height: h }); const c = o.children.filter(c => c.modelData !== undefined); s += h + ": " + c.map(c => c.y + "+" + c.height).join(" ") + "  "; o.destroy() } console.log(JSON.stringify(hs), s) }
 Component { id: mk; G { } }
 Component.onCompleted: { const F = 1; r([[20, F], [0, F]], [100, 1000, 10]); r([[0, F], [0, F]], [100]); r([[0, F], [20, 0], [0, F], [7, F]], [100, 1000]); r([[0, 50], [20, 0], [10, 30]], [60, 100, 1000]); r([[0, 50], [20, 60]], [60, 100, 1000]); r([[0, F], [20, 60]], [60, 100, 1000]); r([[40, F, 10], [20, F, 0], [0, F]], [30, 50, 70]); Qt.quit() }
}
