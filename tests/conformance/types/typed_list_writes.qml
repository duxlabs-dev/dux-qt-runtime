import QtQuick
Item { id: r
 property list<int> li: [3, 1, 2]
 property list<string> ls: ["x", "y"]
 property list<real> lr: [0.5, 1]
 property list<bool> lb: [true]
 property var v: [1, 2]
 property int i; property real d; property point p; property rect q; property color c; property vector3d w; property url u; property date dt; property font f; property QtObject o; property size sz
 property point bound: li
 property url boundUrl: ls
 function t(n, f) { let x; try { x = f() } catch (e) { x = "! " + e } console.log(n, x) }
 Component.onCompleted: {
  for (const k of ["li", "ls", "lr", "lb", "v"]) for (const to of ["i", "d", "p", "q", "c", "w", "u", "dt", "f", "o", "sz"]) t(to + " = " + k, () => { r[to] = r[k]; return to === "f" ? "set" : r[to] })
  for (const k of ["li", "ls"]) t("family " + k, () => { let f = Qt.font({ pointSize: 9 }); f.family = r[k]; return f.family.length })
  t("binding", () => { r.dt = Qt.binding(() => r.li) }); t("binding", () => { r.p = Qt.binding(() => undefined) })
  Qt.quit() }
}
