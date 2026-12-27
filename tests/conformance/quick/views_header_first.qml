import QtQuick
Window { width: 100; height: 100; visible: true
 component L: ListView { width: 100; height: 100; header: Rectangle { objectName: "h"; height: 10; width: 5 } footer: Rectangle { objectName: "f"; height: 10; width: 5 } delegate: Rectangle { objectName: "d"; height: 10; width: 5 } }
 L { id: a; model: 2 } L { id: b; model: 0 } L { id: d; footer: null; model: 1 } GridView { id: e; header: a.header; footer: a.footer; model: 1; delegate: a.delegate }
 L { id: f; model: 0; width: 0; height: 0 }
 function n(l) { return l.contentItem.children.map(c => c.objectName + c.z).join(" ") }
 Timer { interval: 100; running: true; onTriggered: { for (const l of [a,b,d,e,f]) console.log(n(l)); d.footer = a.footer; b.header = null; b.header = a.header; console.log(n(d), "|", n(b)); Qt.quit() } }
}
