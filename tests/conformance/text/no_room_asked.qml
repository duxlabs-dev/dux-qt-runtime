import QtQuick
Item { id: r; width: 300; height: 200
  function p(n, t) { console.log(n, "h", t.height, "lines", t.lineCount, t.truncated, "ch", t.contentHeight, t.contentWidth > 0); console.log(n, "  iw", t.implicitWidth > 20, t.implicitHeight, t.height, t.lineCount, t.truncated, t.contentHeight, t.contentWidth > 0) }
  component P: Text { font.family: "Google Sans Flex"; font.pixelSize: 16 }
  P { id: a; width: 0; elide: Text.ElideRight } P { id: b; width: -5; elide: Text.ElideRight } P { id: c; width: -5 } P { id: d; width: 0; elide: Text.ElideRight; wrapMode: Text.Wrap; maximumLineCount: 2 } P { id: e; width: -5; text: "Some words"; wrapMode: Text.Wrap }
  P { id: f; width: 0; elide: Text.ElideRight; text: "Some words" } P { id: g; width: 0; elide: Text.ElideRight; maximumLineCount: 1 } P { id: h; width: -5; elide: Text.ElideRight; visible: false }
  Component.onCompleted: { const all = {a, b, c, d, e, f, g, h}; for (const n in all) p(n, all[n]); f.text = ""; p("f", f); g.width = -5; p("g", g);  Qt.quit() } }
