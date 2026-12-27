// How roles treat values of another kind, which differs for each way to give one.
import QtQuick
Item { id: r
 Component { id: made; ListModel {} }
 readonly property var kinds: ({ num: 1, text: "a", bool: true, list: [{ a: 1 }], empty: [], obj: { x: 1 }, date: new Date(5), item: r, func: () => 1, url: Qt.url("x"), color: Qt.rgba(1, 0, 0, 1), point: Qt.point(1, 2), font: Qt.font({ bold: true }), nul: null, undef: undefined, nan: NaN, rx: /a/, vec: Qt.vector3d(1, 2, 3), nums: [1, 2], err: new Error("e") })
 function show(m) { let s = []; for (let i = 0; i < m.count; i++) s.push(Object.keys(m.get(i)).join() + ":" + typeof m.get(i).s + ":" + m.get(i).s); console.log("  ", m.count, s.join(" | ").replace(/0x[0-9a-f]+/g, "0x")) }
 function t(what, f) { console.log(what); const m = made.createObject(r); try { f(m) } catch (e) { console.log("!", e) } show(m) }
 Component.onCompleted: {
  const all = ["num", "text", "bool", "url", "date", "obj", "list", "func", "nul", "undef", "nan"]
  for (const a of all) {
   t("append " + a, m => m.append({ s: kinds[a] })); t("append two " + a, m => m.append([{ s: kinds[a] }, { s: kinds[a] }])); t("insert " + a, m => m.insert(0, { s: kinds[a] }))
   t("set new role " + a, m => { m.append({ n: 1 }); m.set(0, { s: kinds[a] }) }); t("set new row " + a, m => m.set(0, { s: kinds[a] })); t("setProperty new role " + a, m => { m.append({ n: 1 }); m.setProperty(0, "s", kinds[a]) })
   for (const b of all) {
    t("append " + a + " " + b, m => { m.append({ s: kinds[a] }); m.append({ s: kinds[b] }) }); t("setProperty " + a + " " + b, m => { m.append({ s: kinds[a] }); m.setProperty(0, "s", kinds[b]) })
    // Qt crashes when it writes some lists.
    if (b != "list" && !(a == "obj" && b == "url")) { t("set " + a + " " + b, m => { m.append({ s: kinds[a] }); m.set(0, { s: kinds[b] }) }); t("write " + a + " " + b, m => { m.append({ s: kinds[a] }); m.get(0).s = kinds[b] }) }
   }
  }
  Qt.quit() }
}
