import QtQuick
Item { width: 400; height: 400; id: root
 Row { id: a; Repeater { model: 1; Rectangle { y: a.height / 2; width: 10; height: 32 } } }
 Row { id: b; Repeater { model: 1; Rectangle { y: (b.height - height) / 2; width: 10; height: 32 } } }
 Row { id: c; Repeater { model: 1; Rectangle { y: (c.height - height) / 2; width: 10; height: root.width - 368 } } }
 Row { id: d; Repeater { model: 1; Rectangle { property real q: d.height / 2; width: 10; height: 32 } } }
 Row { id: e; Rectangle { y: e.height / 2; width: 10; height: 32 } }
 Row { id: f; Repeater { model: 1; Rectangle { x: 5; y: f.height; width: 10; height: 32 } } }
 Column { id: g; Repeater { model: 1; Rectangle { x: g.width; width: 10; height: 32 } } }
 Column { id: h; Repeater { model: 1; Rectangle { x: h.width; width: 10; height: 32; onXChanged: console.log("hx", x) } } }
 Row { id: j; onHeightChanged: console.log("jh", height); Repeater { model: 1; Rectangle { y: j.height / 2; width: 10; height: 32; onYChanged: console.log("jy", y) } } }
 Component.onCompleted: { console.log(a.children[0].y, b.children[0].y, c.children[0].y, d.children[0].q, e.children[0].y, f.children[0].y, g.children[0].x, h.children[0].x, j.children[0].y); Qt.quit() }
}
