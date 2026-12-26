import QtQuick

// A binding that already ran for a change isn't told of it again, whichever way it came to know.
Item { id: r
  property int a: 1; property int w: 5
  function l(w, v) { console.log(w, v); return v }
  property int p: l("p", a * 2)
  property int q: l("q", a + p)
  property int s: l("s", a + q + p)
  property int t: l("t", a > 1 ? p : a)
  property int u: l("u", p > 3 ? p : a + p)
  property int x1: l("x1", p + q); property int x2: l("x2", q + p)
  Component.onCompleted: { console.log("--"); a = 2; console.log("--"); a = 3; a = 1; Qt.quit() }
}
