import QtQuick
Item { id: r; width: 300; height: 200
  function p(n, t) { console.log(n, "h", t.height, "lines", t.lineCount, t.truncated, "ch", t.contentHeight, t.contentWidth > 0, "bl", t.baselineOffset > 0); console.log(n, "  ih", t.implicitHeight, t.height); console.log(n, "  iw", t.implicitWidth > 20, t.implicitHeight, t.height, t.lineCount, t.truncated, t.contentHeight, t.contentWidth > 0) }
  component G: Text { font.family: "Google Sans Flex"; font.pixelSize: 16 }
  component P: G { elide: Text.ElideRight; width: 0; text: "Select File" }
  P { id: a }
  P { id: c; onHeightChanged: { } }
  P { id: d; onLineCountChanged: { } }
  P { id: f; property real iw: implicitWidth }
  P { id: g; property real ih: implicitHeight }
  G { id: j; width: r.nw; text: "Select File"; elide: Text.ElideRight }
  G { id: k; width: -5; text: "Select File"; elide: Text.ElideRight }
  G { id: l; width: 0; text: "Select File"; elide: Text.ElideRight; padding: 3 }
  G { id: m; width: 0; text: "Select File"; elide: Text.ElideRight; wrapMode: Text.Wrap }
  G { id: n; width: 0; text: "Select File"; elide: Text.ElideRight; maximumLineCount: 2; wrapMode: Text.Wrap }
  G { id: o; width: 0; text: "Select File"; wrapMode: Text.Wrap }
  G { id: q; width: 0; text: "Select File"; elide: Text.ElideMiddle }
  G { id: s; width: 40; text: "Select File"; elide: Text.ElideRight }
  G { id: t; width: 0; text: "Select File"; elide: Text.ElideRight; height: 0 }
  G { id: u; width: 0; text: "<b>Select</b> File"; elide: Text.ElideRight }
  G { id: v; text: "Select File"; elide: Text.ElideRight; height: 0 }
  G { id: w; text: "Select File"; elide: Text.ElideRight; height: 0; width: 100; wrapMode: Text.Wrap }
  Item { width: 0; G { id: x; anchors.left: parent.left; anchors.right: parent.right; text: "Select File"; elide: Text.ElideRight } }
  G { id: y; width: 0; text: "Select File"; elide: Text.ElideRight; visible: false }
  Column { width: 0; id: col; G { id: z; width: parent.width; text: "Select File"; elide: Text.ElideRight } }
  property real nw: 0
  Component.onCompleted: { const all = {a, c, d, f, g, j, k, l, m, n, o, q, s, t, u, v, w, x, y}; console.log(col.height); for (const n in all) p(n, all[n]); p("z", z); console.log(col.height); console.log("---");
    for (const n in all) { all[n].width = 0; all[n].text = "Other File"; p(n, all[n]) } console.log("---"); for (const n of ["a", "s", "o"]) { all[n].width = 200; p(n, all[n]); all[n].width = 0; p(n, all[n]) } Qt.quit() } }
