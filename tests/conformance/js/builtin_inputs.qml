// What the builtins make of values that are no text and no number.
import QtQuick
Item { id: r; objectName: "o"
 property font f
 function t(n, g) { let x; try { x = g() } catch (e) { x = "! " + e } console.log(n, JSON.stringify(x)) }
 Component.onCompleted: {
  for (const u of [Qt.url("a b"), Qt.point(1, 2), new Date(0), Qt.rgba(1, 0, 0, 1)]) {
   t("encode", () => encodeURIComponent(u)); t("decode", () => decodeURI(u)); t("escape", () => escape(u)); t("unescape", () => unescape(u)); t("parseInt", () => parseInt(u)); t("parseFloat", () => parseFloat(u))
   t("concat", () => "x".concat(u)); t("indexOf", () => ("x" + u).indexOf(u)); t("includes", () => ("x" + u).includes(u)); t("starts", () => ("" + u).startsWith(u)); t("split", () => ("x" + u + "y").split(u)); t("replace", () => ("x" + u + "y").replace(u, "z")); t("replace2", () => "xay".replace("a", u)); t("match", () => ("" + u).match(u)); t("search", () => ("" + u).search(u)); t("join", () => [1, 2].join(u)); t("key", () => ({ [u]: 1 })); t("in", () => u in { "a b": 1 }); t("regexp", () => new RegExp(u).source); t("test", () => /a/.test(u)); t("exec", () => /a/.exec(u)); t("Number", () => Number(u)); t("Symbol", () => Symbol(u).toString()); t("pad", () => "x".padStart(30, u)); t("trim", () => String.prototype.trim.call(u)); t("slice", () => String.prototype.slice.call(u, 0, 3)); t("charAt", () => String.prototype.charAt.call(u, 0)); t("upper", () => String.prototype.toUpperCase.call(u)); t("Date", () => new Date(u).getTime()); t("max", () => Math.max(u, 1)); t("isNaN", () => isNaN(u)); t("arr", () => [u].toString()); t("sort", () => [u, "a", "b"].sort()); t("lt", () => u < "b"); t("template", () => String.raw`${u}`); t("md5", () => Qt.md5(u)); t("arg", () => "%1".arg(u)); t("parse", () => JSON.parse(u)); t("get", () => ({ "a b": 5 })[u]); t("Object", () => Object.prototype.toString.call(u)); t("proto", () => Object.prototype.hasOwnProperty.call({ "a b": 1 }, u)); t("eq", () => u == "a b"); t("case", () => { switch (u) { case "a b": return 1; default: return 2 } }); t("repeat", () => "a".repeat(u)); t("codePoint", () => String.fromCharCode(u)); t("codeAt", () => "abc".charCodeAt(u)); t("lastIndexOf", () => ("x" + u).lastIndexOf(u))
  }
  Qt.quit() }
}
