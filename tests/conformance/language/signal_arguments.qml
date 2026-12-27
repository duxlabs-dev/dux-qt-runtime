// Signal arguments convert as JavaScript values do.
import QtQuick
Item { id: r
 property var v
 property url pu
 onPuChanged: console.log("pu", pu)
 signal told(var x)
 onTold: x => { console.log("told", x, typeof x); v = x }
 signal two(int x, var y)
 onTwo: (x, y) => console.log("two", x, y, typeof y)
 signal s1(string s)
 onS1: s => console.log("s", JSON.stringify(s), typeof s)
 signal n1(real n)
 onN1: s => console.log("n", s)
 signal i1(int n)
 onI1: s => console.log("i", s)
 signal b1(bool b)
 onB1: b => console.log("b", b)
 signal u1(url u)
 onU1: u => console.log("u", u)
 signal c1(color c)
 onC1: c => console.log("c", c)
 signal p1(point p)
 onP1: p => console.log("p", p)
 signal z1(size p)
 onZ1: p => console.log("z", p)
 signal rc1(rect p)
 onRc1: p => console.log("rc", p)
 signal v1(vector3d p)
 onV1: p => console.log("v3", p)
 signal d1(date p)
 onD1: p => console.log("d", p)
 signal l1(list<int> p)
 onL1: p => console.log("l", p, p.length)
 signal ls(list<string> p)
 onLs: p => console.log("ls", p, p.length)
 signal f1(font p)
 onF1: p => console.log("f", p.pixelSize)
 signal o1(Item o)
 onO1: p => console.log("o", p ? p.objectName : p)
 signal q1(QtObject o)
 onQ1: p => console.log("q", p ? p.objectName : p)
 objectName: "root"
 function m1(x: int, u: url) { console.log("m", x, u) }
 Text { id: tx; width: 3; height: 4; objectName: "text" }
 QtObject { id: q; objectName: "plain" }
 readonly property var all: [1, -2.5, "1", "x", "", " 7 ", null, undefined, true, false, [], [1], ["x"], [[2]], [1, 2], ({ x: 1, y: 2 }), r, q, tx, NaN, Infinity, Qt.rgba(1, 0, 0, 1), "red", new Date(5), new Date(NaN), Qt.point(1, 2), Qt.size(1, 2), Qt.rect(1, 2, 3, 4), Qt.vector3d(1, 2, 3), "1,2", "1x2", "1,2,3x4", "1,2,3", "2020-01-02", ({ valueOf: () => 9 }), ({ toString: () => "8" }), /a/]
 function go(n) { console.log("==", n); for (let i = 0; i < all.length; i++) { console.log(i); try { r[n](all[i]) } catch (e) { console.log("!", e) } } }
 Component.onCompleted: {
  told(Qt.url("b")); console.log(typeof v, v instanceof Object, v == Qt.url("b"), v === Qt.url("b"), JSON.stringify(v)); two(2, Qt.url("c")); u1("c"); u1("http://h/p")
  for (const n of ["i1", "n1", "s1", "b1", "c1", "p1", "z1", "rc1", "v1", "d1", "l1", "ls", "o1", "q1"]) go(n)
  for (const u of ["1:2", "a:b", ":a", "1970-01-01T00:00:00", "a b:c", "x/a:b", "\u007f", "ab c", "é:a", "a_b:c", "?a:b", "#a:b", "a\r", "http://a b/", "//h/p"]) { pu = u; console.log(JSON.stringify(u), Qt.url(u), Qt.resolvedUrl(u)) }
  Qt.quit() }
}
