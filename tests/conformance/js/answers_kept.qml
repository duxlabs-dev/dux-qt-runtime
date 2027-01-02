import QtQuick
// What code read or called before, in the same loop or long ago, when it has changed since.
Item { id: r; property int n: 0; property int twice: n * 2; property var log: []; property list<Item> all; property Item it; property int deep: 0
 onNChanged: { log.push(n); if (n === 5) n = 50 } onItChanged: if (it === a) it = b
 signal hit(int x, string s); signal quiet(int x); onHit: (x, s) => { log.push(x + s + typeof s); if (x === 3) { deep = 100; hit(1, "in") } }
 component Row: Item { id: row; property int k: 1; function own() { return k } property var get: () => row.k + own() + inner.zz; Item { id: inner; property int zz: 8 } }
 component Sub: Row { property string k2: "s"; function own() { return k * 10 } }
 Component { id: c; Row {} } Loader { id: ld; sourceComponent: c } Item { id: p } Item { id: a; objectName: "a" } Item { id: b; objectName: "b" } Sub { id: sub }
 function typed(x: Row): Item { return x } function flush(name) { console.log(name, log.join(" ")); log = [] }
 function attempt(name, f) { try { const x = f(); console.log(name, x === null ? "null" : x instanceof Item ? x.objectName || "item" : x) } catch (e) { console.log(name, "!") } }
 Component.onCompleted: {
  const f = () => { const seen = []; for (let i = 0; i < 6; i++) { n++; seen.push(n + ":" + twice + ":" + r.n) } return seen.join(" ") }; console.log(f()); flush("n")
  for (let i = 0; i < 3; i++) { n = i + 0.5; r.n++; log.push(n, r.n) } n += { valueOf() { n = 60; return 4 } }; flush("rounded")
  hit(3.7, 5); hit({ valueOf() { deep++; return 2 } }, null); quiet("5"); quiet({ valueOf() { log.push("asked"); return 1 } }); const g = x => log.push("got " + x); quiet.connect(g); quiet(4); quiet.disconnect(g); quiet(5); flush("hit " + deep)
  const one = c.createObject(r, { objectName: "one" }), two = c.createObject(r, { k: 2 }), get = one.get, own = one.own
  for (let i = 0; i < 3; i++) { one.k++; log.push(get(), own(), two.get(), sub.get(), typed(one) === one, typed(two) === one, typed(null)) } flush("rows")
  it = a; console.log(it.objectName); it = a; console.log(it.objectName); attempt("wrong", () => typed(a)); attempt("not an item", () => it = c); attempt("null", () => it = null)
  const old = ld.item.get; for (let i = 0; i < 3; i++) { ld.active = false; ld.active = true; ld.item.k = i; log.push(ld.item.get()) } gc(); log.push(ld.item.get()); flush("loaded")
  all = [one, two]; for (let i = 0; i < all.length; i++) { if (i === 0) all.push(sub); log.push(all.length, all[i].k) } for (const x of all) { log.push(x.k); if (x === two) all.pop() } for (let i = 0; i < all.length; i++) { all[i] = all[1 - i]; log.push(all[0] === all[1]) } flush("list")
  for (const x of [a, b]) { log.push(p.data.length); p.data.push(x); log.push(p.data.length, p.children.length, p.data[p.data.length - 1] === x) } const held = p.data; p.data.pop(); log.push(held.length, held.pop() === a, p.data.length); flush("data")
  log.push(held.includes(a), held.nothing); Array.prototype.nothing = 1; log.push(held.includes(a), held.nothing); delete Array.prototype.nothing; log.push(held.nothing); flush("prototype")
  one.destroy(); attempt("before", () => get()); Qt.callLater(() => { attempt("after", () => get()); attempt("own", () => own()); attempt("typed", () => typed(one)); attempt("loaded", () => old()); attempt("list", () => all.length); Qt.quit() })
 }
}
