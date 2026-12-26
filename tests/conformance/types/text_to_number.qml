import QtQuick
Item { id: r
 property int i; property real n; property list<int> l; property list<real> ln
 function s(p, v) { try { r[p] = v; console.log(p, JSON.stringify(v), r[p]) } catch (x) { console.log(p, JSON.stringify(v), "! " + x) } }
 function ti(x: int): int { return x }
 Component.onCompleted: {
  for (const v of ["", " ", "5", " 5 ", "0x10", "1e3", "5.5", "-3", "+3", "1e400", "Infinity", "NaN", "0b11", "0o7", "010", "5px", ".5", "5.", "2147483648", "4294967297", "1e10", "-1e10", "inf", "nan"]) { s("i", v); if (!/^[in]/.test(v)) { s("n", v); s("l", [v]); s("ln", [v]) } console.log("ti", ti(v)) }
  for (const v of [1e21, -1e21, 1e10, 4294967296, NaN, Infinity, -Infinity, 2.5, 3.5, -2.5]) { s("i", v); s("l", [v]); r.l[0] = v; console.log(r.l, ti(v)) }
  Qt.quit() }
}
