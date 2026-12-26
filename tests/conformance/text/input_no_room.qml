import QtQuick

Item { id: r
  function s(n, a) { console.log(n, a.width, a.height, "|", a.implicitWidth, a.implicitHeight, "|", a.contentWidth, a.contentHeight, "") }
  component T: TextInput { font.family: "Google Sans Flex"; font.pixelSize: 14; wrapMode: TextInput.Wrap; text: "onetwo three" }
  T { id: a; width: 0 } T { id: b; width: 0; padding: 6 } T { id: c; width: 5 } T { id: d; width: -5 } T { id: e; width: 13; padding: 6 } T { id: f; width: 12; padding: 6 } T { id: g; width: 10; padding: 6 } T { id: h; width: 0; wrapMode: TextInput.WordWrap }  T { id: i; width: 5; wrapMode: TextInput.WordWrap }
  Component.onCompleted: { const n = { a, b, c, d, e, f, g, h, i }; for (const k in n) s(k, n[k]); a.width = 60; s("a60", a); a.width = 0; s("a0", a); Qt.quit() }
}
