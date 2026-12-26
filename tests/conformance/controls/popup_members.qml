import QtQuick
import QtQuick.Controls
Item { id: r; width: 200; height: 200
  component M: Popup { id: p; property string state: "mine"; property var data: [1]; property int layer: 3; property real left: 4; property real rotation: 90; property var children: [1,2]; onStateChanged: console.log("state", state); signal hovered(); onHovered: console.log("hovered"); function update() { return "updated" } }
  M { id: m; width: 50; Item { id: inside } }
  Menu { id: n; property int transform: 2 }
  Component.onCompleted: { console.log(m.state, m.data, m.layer, m.left, m.rotation, m.children, m.update()); m.state = "x"; m.hovered(); m.rotation = 45; console.log(m.contentItem.rotation, inside.parent === m.contentItem);
    console.log(m instanceof Item, m instanceof Popup, n instanceof Popup, n instanceof Item, m as Item, n.transform, m.contentItem instanceof Item, m instanceof QtObject, m as Popup === m);
    for (const t of ["states: []", "layer.enabled: true", "transform: []", "children: []", "onStateChanged: { }", "onChildrenChanged: { }", "smooth: true", "data: []", "objectName: 'x'"]) { let what = "made"; try { Qt.createQmlObject("import QtQuick.Controls; Popup { " + t + " }", r) } catch (e) { what = e.qmlErrors[0].message } console.log(t, what) }
    Qt.quit() } }
