import QtQuick
Item { id: root
  function kind(v) { return v === null ? "null" : v instanceof Date ? "date " + v.getTime() : v instanceof RegExp ? "re " + v : Array.isArray(v) ? "arr[" + v.map(kind) + "]" : typeof v == "object" ? "{" + Object.keys(v).map(k => k + ":" + kind(v[k])) + "}" : typeof v + " " + v }
  property int waiting: 0
  WorkerScript { id: w; onReadyChanged: console.log("ready", ready); onSourceChanged: console.log("source"); onMessage: m => { console.log(m.n, m.got, "|", kind(m.back)); if (--waiting == 0) Qt.quit() } source: "worker_values/echo.js"; Component.onCompleted: console.log("completed", ready) }
  Component.onCompleted: { console.log("root", w.ready, String(w.source).slice(-7)); let all = [1, "s", true, null, undefined, [1, [2, "x"]], { a: 1, b: { c: [] } }, new Date(5), /a+/gi, NaN, -0, 1e300, root, function() {}, Qt.point(1, 2), Qt.color("red"), Qt.url("http://x/"), { f: function() {}, o: root }, new Map([[1, 2]]), "é\u{1f600}", [, 1], new ArrayBuffer(3), Symbol("x")]; waiting = all.length; for (let a of all) try { w.sendMessage(a) } catch (e) { console.log("threw", e); --waiting } ; console.log("sent", w.sendMessage(), w.sendMessage(1, 2)); waiting += 2 }
}
