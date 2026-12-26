import QtQuick

// An empty text that is to be fitted: its height waits until someone asks for the implicit size.
Item { id: r
  property real w: 0
  function s(n, o) { console.log(n, o.width, o.height, o.contentHeight, o.lineCount, "|", o.implicitWidth, o.implicitHeight, "|", o.width, o.height) }
  component T: Text { width: r.w; font.family: "Google Sans Flex"; font.pixelSize: 14; elide: Text.ElideRight; wrapMode: Text.NoWrap }
  T { id: a; fontSizeMode: Text.HorizontalFit }
  T { id: b }
  T { id: c; fontSizeMode: Text.HorizontalFit; text: "abc" }
  T { id: d; fontSizeMode: Text.HorizontalFit; minimumPixelSize: 12 }
  Item { id: p; Text { id: e; width: r.w; fontSizeMode: Text.HorizontalFit; elide: Text.ElideRight; font.family: "Google Sans Flex"; font.pixelSize: 14 } y: -e.height }
  Component.onCompleted: { r.w = -32; for (const o of [a,b,c,d,e]) s("neg", o); r.w = 50; for (const o of [a,b,c,d,e]) s("50", o); r.w = -32; for (const o of [a,b,c,d,e]) s("neg", o); r.w = 0; for (const o of [a,b,c,d,e]) s("0", o);  Qt.quit() }
}
