import QtQuick
Item { id: r
 property font own
 property point pt: Qt.point(1, 2)
 function t(n, f) { let x; try { x = f() } catch (e) { x = "! " + e } console.log(n, x) }
 function set(v, k, x) { v[k] = x; return v[k] }
 Component.onCompleted: {
  const all = { number: 5, nan: NaN, minusZero: -0, big: 1e21, fraction: 1.5, yes: true, object: { a: 1 }, undef: undefined, nul: null, list: ["a"], url: Qt.url("a"), date: new Date(3), item: r, text: "7", bad: "x" }
  for (const k in all) { t("family " + k, () => set(Qt.font({ pointSize: 9 }), "family", all[k])); t("x " + k, () => set(Qt.point(1, 2), "x", all[k])) }
  for (const k of ["minusZero", "url"]) t("bold " + k, () => set(Qt.font({ pointSize: 9 }), "bold", all[k]))
  t("function", () => { r.own.family = () => 1 }); t("function", () => { r.pt.x = () => 1 }); t("function", () => set(Qt.point(1, 2), "x", () => 1))
  t("url", () => { r.pt.x = Qt.url("a") }); t("after", () => r.pt)
  t("font", () => Qt.font({ pointSize: NaN }).bold); t("font", () => Qt.font({ family: 5 }).family)
  for (const n of [-1, -5, 5, 1.5, -1.5, 1e10, 2147483647, -2147483647, NaN]) { "a".arg(n); console.log("%1".arg(n)) }
  t("arg", () => "a".arg()); t("arg", () => "%1".arg())
  t("radix", () => (5).toString(1)); t("radix", () => (5).toString(null)); t("delete", () => delete (5).x)
  Qt.quit() }
}
