import QtQuick
import QtQuick.Controls
import QtQuick.Templates as T
Window { id: w; width: 300; height: 200; visible: true
 component N: Item { Component.onCompleted: console.log("made", objectName) }
 function kids(n, o) { let a = []; for (let i = 0; i < o.children.length; i++) a.push(o.children[i].objectName || "?"); console.log(n, a.join(" ")) }
 component A: T.Button { background: N { objectName: "b" } contentItem: N { objectName: "c" } N { objectName: "x" } }
 component B: T.Button { background: N { id: bg; objectName: "b" } N { objectName: "x"; width: bg.width } }
 component C: A { N { objectName: "y" } }
 component D: T.Button { N { objectName: "x" } background: N { id: bg; objectName: "b" } }
 component E: T.Button { background: N { objectName: "b" } N { objectName: "x" } }
 component F: T.Button { id: f; background: Item { objectName: "b" } N { objectName: "x"; width: f.background.width } }
 component G: T.Button { id: f; background: N { objectName: "b" } N { objectName: "x"; Component.onCompleted: console.log("x sees", f.background) } }
 component H: T.Control { padding: 3; background: N { objectName: "b" } N { objectName: "x" } contentItem: N { objectName: "c" } }
 component I: T.Control { background: Item { objectName: "b" } contentItem: Item { objectName: "c" } implicitHeight: contentItem.height; N { objectName: "x" } }
 A { id: a } B { id: b } C { id: c } D { id: d } E { id: e } F { id: f } G { id: g } H { id: h } I { id: i }
 E { id: j; background: N { objectName: "b2" } }
 E { id: k; N { objectName: "z" } }
 component T1: Control { contentItem: N { objectName: "c" } background: N { objectName: "b"; Component.onCompleted: console.log("in", parent === k2) } }
 T1 { id: k2 } CheckBox { id: k3; indicator: N { objectName: "i" } contentItem: N { objectName: "c" } } Slider { id: k4; handle: N { objectName: "h" } background: N { objectName: "b" } } Control { id: k5 } Button { id: k6; contentItem: N { objectName: "c" } }
 Component.onCompleted: { const all = {a, b, c, d, e, f, g, h, i, j, k, k2, k3, k4, k5, k6}; for (const n in all) kids(n, all[n]);
  Qt.quit() }
}
