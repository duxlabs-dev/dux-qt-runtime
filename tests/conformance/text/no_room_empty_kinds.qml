import QtQuick

// Which empty texts have no room, and that one once laid out stays.
Item { id: r
  function s(n, o) { console.log(n, o.width, o.height, o.contentHeight, o.lineCount, "|", o.implicitWidth, o.implicitHeight, "|", o.width, o.height) }
  component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 14; elide: Text.ElideRight; fontSizeMode: Text.HorizontalFit }
  T { id: a; width: 0 }
  T { id: b; width: 0; fontSizeMode: Text.VerticalFit }
  T { id: c; width: 0; fontSizeMode: Text.FixedSize }
  T { id: d; width: 0; elide: Text.ElideNone }
  T { id: e; width: 0; wrapMode: Text.Wrap }
  T { id: f; width: 0; height: 0; }
  T { id: g; width: 10; height: 0; wrapMode: Text.Wrap }
  T { id: h; width: -5 }
  T { id: i; width: 50 }
  Component.onCompleted: { for (const o of [a,b,c,d,e,f,g,h,i]) s("0", o); i.width = -4; s("i", i); i.width = -10; s("i", i); i.width = 0; s("i", i);  Qt.quit() }
}
