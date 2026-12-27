import QtQuick
import QtQuick.Shapes

// Lines placed by the size of a shape that has no other size than theirs: each change goes round once.
Window { visible: true; width: 300; height: 200; id: top
  function l(w, v) { console.log(w, v.toFixed(2), root.width.toFixed(2), root.height.toFixed(2)); return v }
  Shape { id: root; property real e: 5; property real g: 0; property real arm: Math.max(g, 12)
   ShapePath { strokeColor: "red"; strokeWidth: 1.5; capStyle: ShapePath.RoundCap; fillColor: "transparent"
    PathMove { x: top.l(" mx", root.width - root.e); y: top.l(" my", root.height - root.e - root.arm) }
    PathLine { x: top.l(" lx", root.width - root.e); y: top.l(" ly", root.height - root.e - root.g) }
    PathArc { x: top.l(" ax", root.width - root.e - root.g); y: top.l(" ay", root.height - root.e); radiusX: root.g; radiusY: root.g }
    PathLine { x: top.l(" bx", root.width - root.e - root.arm); y: top.l(" by", root.height - root.e) }
  } }
  Timer { interval: 50; running: true; onTriggered: { console.log("end", root.width, root.height); Qt.quit() } }
}
