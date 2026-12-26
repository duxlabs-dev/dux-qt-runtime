import QtQuick

// A text that has no room between its paddings, or less than for a letter.
Item { id: r
  function s(n, a) { console.log(n, a.width, a.height, "|", a.implicitWidth, a.implicitHeight, "|", a.contentWidth, a.contentHeight, a.lineCount) }
  component T: TextEdit { font.family: "Google Sans Flex"; font.pixelSize: 14; wrapMode: TextEdit.Wrap; text: "one\ntwo three" }
  T { id: a; width: 0 } T { id: b; width: 0; padding: 6 } T { id: c; width: 5 } T { id: d; width: -5 } T { id: e; width: 13; padding: 6 } T { id: f; width: 12; padding: 6 } T { id: g; width: 10; padding: 6 } T { id: h; width: 0; wrapMode: TextEdit.WordWrap }  T { id: i; width: 5; wrapMode: TextEdit.WordWrap }
  T { id: j; width: 0; textFormat: TextEdit.RichText }
  Component.onCompleted: { const n = { a, b, c, d, e, f, g, h, i, j }; for (const k in n) s(k, n[k]); a.width = 60; s("a60", a); a.width = 0; s("a0", a); Qt.quit() }
}
