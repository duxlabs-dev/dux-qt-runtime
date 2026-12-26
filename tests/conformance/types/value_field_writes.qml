import QtQuick
Item { id: r; property size s; property point p; property rect q; property font f; property vector3d v
 function t(s, f) { try { console.log(s, f()) } catch (e) { console.log(s, e.message) } }
 Component.onCompleted: {
  t("nan", () => { s.width = NaN; return s }); t("undef", () => { s.width = undefined; return s }); t("null", () => { s.width = null; return s }); t("str", () => { s.width = "abc"; return s }); t("obj", () => { s.width = {}; return s }); t("arr", () => { s.width = [3]; return s });
  t("rect", () => { q.width = "x"; return q }); t("p", () => { p.x = undefined; return p }); t("v", () => { v.x = "k"; return v }); t("font", () => { f.pixelSize = "abc"; return f.pixelSize }); t("fontn", () => { f.pixelSize = NaN; return f.pixelSize }); t("bold", () => { f.bold = "x"; return f.bold }); t("fam", () => { f.family = undefined; return f.family }); t("no", () => { s.nothing = 3; return s });
  t("whole", () => { r.s = Qt.point(1, 2); return s }); t("whole0", () => { r.s = null; return s }); t("whole1", () => { r.s = { width: 3 }; return s }); t("whole2", () => { r.s = undefined; return s }); t("whole3", () => { r.s = "abc"; return s })
  Qt.quit() } }
