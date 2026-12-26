import QtQuick
import QtQml.Models
Window { width: 100; height: 100; visible: true
 Component { id: co; Item { required property int index; objectName: "d" + index; z: 5; Component.onCompleted: console.log("make", index, z); onZChanged: console.log("z", index, z) } }
 Component { id: c2; Item { required property int index; objectName: "e" + index; z: 7 - index; onZChanged: console.log("z", index, z)  } }
 component P: PathView { path: Path { startX: 0; startY: 0; PathLine { x: 50; y: 50 } } }
 P { id: a; model: 2; delegate: co; }
 P { id: b; model: 2; delegate: c2 }
 P { id: c; model: 2; delegate: Item { z: PathView.isCurrentItem ? 9 : 8; objectName: "f"; property real zz: PathView.zz ?? 0 } }
 P { id: d; model: ObjectModel { Item { objectName: "g" } Item { objectName: "h"; z: 4 } } }
 function n(l) { return l.children.map(c => c.objectName + "z" + c.z).join(" ") }
 function all(w) { console.log(w); for (const l of [a,b,c,d]) console.log(n(l)) }
 Timer { interval: 100; running: true; onTriggered: { all("first"); Qt.quit() } }
}
