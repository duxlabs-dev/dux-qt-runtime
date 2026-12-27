// Without a function, sort compares everything as text.
import QtQuick
Item { id: r; objectName: "o"
 QtObject { id: q; objectName: "q" }
 function t(n, g) { let x; try { x = g() } catch (e) { x = "! " + e } console.log(n, x) }
 Component.onCompleted: {
  t("nums", () => [10, 9, 1].sort()); t("mixed", () => [10, "9", 1, null, undefined, true].sort()); t("objs", () => [{ a: 1 }, { a: 0 }].sort().map(x => x.a)); t("objs2", () => [{ toString: () => "b" }, { toString: () => "a" }].sort().map(x => "" + x))
  t("nested", () => [[2, 1], [1, 2], [10]].sort().join("|")); t("mix2", () => [{}, "a", "z", [], 3].sort().join("|")); t("items", () => [q, r].sort().length); t("urls", () => [Qt.url("b"), Qt.url("a")].sort()); t("dates", () => [new Date(1e12), new Date(0)].sort().map(d => d.getTime()))
  t("fn", () => [x => x, 1].sort().length); t("maps", () => [new Map(), 1].sort().length); t("sym", () => [Symbol("a"), 1].sort().length); t("null", () => [null, {}].sort().map(x => "" + x)); t("bools", () => [true, false].sort())
  t("enc", () => encodeURIComponent({ toString: () => "a b" })); t("enc", () => encodeURIComponent([1, { toString: () => "a b" }])); t("dec", () => decodeURIComponent({ valueOf: () => 3 })); t("re", () => new RegExp({ toString: () => "a b" }).source); t("re", () => /a/.test({ toString: () => "a b" })); t("enc", () => encodeURIComponent({ toString: () => { throw "x" } })); t("enc", () => encodeURIComponent(q)); t("err", () => new Error({ toString: () => "a b" }).message); t("err", () => new Error({ message: "a b" })); t("bto", () => Qt.btoa({ toString: () => "a b" }))
  Qt.quit() }
}
