// What a font of icons lacks comes from the installed font of no name, not from another loaded one.
import QtQuick
Item { id: root
  component T: Text { font.pixelSize: 20; font.family: "LoadedIcons" }
  FontLoader { source: "loaded_icons/Icons.ttf" }
  FontLoader { id: g; source: "../fonts/GoogleSansFlex-500.ttf" }
  T { id: a; text: "A" }
  T { id: b; text: "Hello" }
  T { id: c; text: "\u{10f09b}Hello\u{10f09b}" }
  T { id: d; text: "é" }
  T { id: e; text: "12" }
  T { id: f; text: "a b" }
  T { id: h; text: "x"; font.bold: true }
  Component.onCompleted: { for (const t of [a,b,c,d,e,f,h]) console.log(t.text, t.width, t.height, t.baselineOffset, t.fontInfo.family); Qt.quit() }
}
