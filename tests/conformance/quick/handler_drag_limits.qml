import QtQuick
Window { visible: true; width: 300; height: 200
 property var input: ["press 10 10", "move 40 10", "move 60 60", "call r", "move 200 10", "call r", "release", "call r", "press 160 10", "move 190 10", "call r", "release", "call r"]
function r() { console.log(b.x, b.y, h.activeTranslation, h.persistentTranslation, h.xAxis.activeValue, h.centroid.position) }
 Rectangle { id: b; width: 50; height: 50; DragHandler { id: h; xAxis.minimum: 0; xAxis.maximum: 150; xAxis.onActiveValueChanged: d => console.log("axis", d, xAxis.activeValue); yAxis.enabled: false; onCentroidChanged: console.log("centroid", centroid.position); onActiveChanged: console.log("active", active) } } }
