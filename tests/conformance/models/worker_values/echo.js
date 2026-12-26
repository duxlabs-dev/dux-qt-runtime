function kind(v) { return v === null ? "null" : v instanceof Date ? "date " + v.getTime() : v instanceof RegExp ? "re " + v : Array.isArray(v) ? "arr[" + v.map(kind) + "]" : typeof v == "object" ? "{" + Object.keys(v).map(k => k + ":" + kind(v[k])) + "}" : typeof v + " " + v }
var n = 0
WorkerScript.onMessage = function(m) { ++n; WorkerScript.sendMessage({ n: n, got: kind(m), back: m }) }
