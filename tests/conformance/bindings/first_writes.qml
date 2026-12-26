import QtQuick
Item { id: r
 component T: QtObject { property string n
  property font f; onFChanged: console.log(n, "f")
  property font g: Qt.font({ pointSize: 9 }); onGChanged: console.log(n, "g")
  property font h: new Date(0); onHChanged: console.log(n, "h")
  property list<int> l; onLChanged: console.log(n, "l", l)
  property matrix4x4 m; onMChanged: console.log(n, "m")
  property real z; onZChanged: console.log(n, "z")
  property real y: -0
  property int fixed: (-2); onFixedChanged: console.log(n, "fixed", fixed) }
 Component { id: k; T { } }
 function t(n, f) { const o = k.createObject(null, { n: n }); for (let i = 0; i < 2; i++) { f(o); console.log(n, i) } }
 Component.onCompleted: {
  for (const f of ["f", "g", "h"]) { t(f + ".bold", o => { o[f].bold = false }); t(f + ".family", o => { o[f].family = o[f].family }); t(f + " itself", o => { o[f] = o[f] }); t(f + " font", o => { o[f] = Qt.font({ pointSize: 9 }) }) }
  t("l itself", o => { o.l = o.l }); t("l empty", o => { o.l = [] }); t("l pop", o => { o.l.pop() }); t("m itself", o => { o.m = o.m }); t("m field", o => { o.m.m11 = 1 })
  t("zero", o => { o.z = -0; console.log(Object.is(o.z, -0), Object.is(o.y, -0)); o.z = 0; console.log(Object.is(o.z, -0)) })
  Qt.quit() }
}
