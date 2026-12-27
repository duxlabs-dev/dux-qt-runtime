import QtQuick
import QtQuick.Shapes

// One made straight into its parent enters the window before its bindings ran.
Window { id: win; visible: true; property real sw: 8
 Component { id: c; Shape { id: root; property real e: 5
   onWidthChanged: console.log("w", width, parent)
   ShapePath { strokeWidth: win.sw; capStyle: ShapePath.RoundCap; startX: { console.log("sx", root.width, root.parent); return root.width - root.e }
   PathLine { x: { console.log("x", root.width, root.parent); return root.width - root.e } y: 5 } } } }
 Item { id: host }
 Loader { id: ld }
 Component.onCompleted: { console.log("-- create"); const o = c.createObject(host); console.log(o.width); console.log("-- loader"); ld.sourceComponent = c; console.log(ld.item.width); console.log("-- incubate"); const i = c.incubateObject(host); if (i.status !== Component.Ready) i.forceCompletion(); console.log(i.object.width); Qt.quit() }
}
