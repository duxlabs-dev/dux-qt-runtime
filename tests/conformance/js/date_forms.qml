// Dates as text, Array.from and JSON.parse of other things.
import QtQml
QtObject { function t(g) { try { console.log(g.toString().length, g()) } catch (e) { console.log("!", e) } }
 Component.onCompleted: { const d = new Date(1e12)
 for (const x of [d, new Date(-1e12), new Date(0)]) { t(() => x.toUTCString()); t(() => x.toGMTString()); t(() => x.toString()); t(() => x.toDateString()); t(() => x.toTimeString()); t(() => x.toLocaleString()); t(() => x.toLocaleDateString()); t(() => x.toLocaleTimeString()); t(() => x.toJSON()); t(() => x.getYear()); t(() => { x.setYear(99); return x.getTime() }); t(() => { x.setYear(2001.5); return x.getTime() }); t(() => { x.setYear(NaN); return x.getTime() }) }
 for (const v of [0, true, "ab", Symbol("x"), null, undefined, NaN, () => 1, { length: 2 }]) { t(() => Array.from(v)); t(() => Object.assign(v, { a: 1 })); }
 for (const v of [{}, [], [1], [1, 2], { toString: () => "[3]" }, null, undefined, true, 5, "", new Date(0), new String("7")]) t(() => JSON.stringify(JSON.parse(v)))
 for (const [a, b] of [["", undefined], ["a", ""], ["", "a"]]) t(() => [a.indexOf(b), a.lastIndexOf(b), a.includes(b), a.search(b), a.startsWith(b), a.indexOf(b, 5), a.indexOf(b, -1)])
 Qt.quit() } }
