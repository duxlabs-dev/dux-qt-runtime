// What the paddings of buttons, boxes, drawers and bars depend on, changed after they are made.
import QtQuick
import QtQuick.Controls.Material
Item { width: 600; height: 600
 Component { id: b; Button { } } Component { id: g; GroupBox { } } Component { id: d; Drawer { } } Component { id: t; ToolBar { } }
 Component.onCompleted: {
  for (const text of ["", "ab"]) for (const flat of [false, true]) for (const src of ["", "../text/images/red.png"]) for (const display of [0, 1, 2, 3]) { const o = b.createObject(this); Object.assign(o, { text, flat, display }); o.icon.source = src; console.log(JSON.stringify(text), flat, src, display, o.leftPadding, o.rightPadding) }
  for (const c of [{}, { title: "x" }, { title: "x", padding: 3 }]) { const o = g.createObject(this, { font: Qt.font({ family: "Demo", pixelSize: 14 }) }); Object.assign(o, c); console.log(o.topPadding, o.bottomPadding, o.leftPadding, o.spacing) }
  for (const edge of [Qt.LeftEdge, Qt.RightEdge, Qt.TopEdge, Qt.BottomEdge]) for (const round of [0, 1]) { const o = d.createObject(this); o.edge = edge; if (round) o.Material.roundedScale = 0; console.log(edge, o.leftPadding, o.rightPadding, o.topPadding, o.bottomPadding) }
  for (const position of [ToolBar.Header, ToolBar.Footer]) { const o = t.createObject(this); o.position = position; console.log(o.leftPadding, o.rightPadding, o.topPadding, o.bottomPadding) }
  Qt.quit() }
}
