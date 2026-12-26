import QtQuick
Item { id: r; width: 300; height: 200
  component P: Text { font.family: "Google Sans Flex"; font.pixelSize: 16; property string n; function p(w) { console.log(n, w, width, height, implicitWidth > 60, implicitWidth === 0, implicitHeight, paintedWidth === 0, contentHeight, truncated, lineCount) } Component.onCompleted: p("done") }
  P { id: a; n: "a"; width: 0; text: "Select File"; elide: Text.ElideRight }
  P { id: b; n: "b"; width: 0; text: "Select File" }
  P { id: c; n: "c"; width: 0; text: "Select File"; elide: Text.ElideRight; height: 30 }
  P { id: d; n: "d"; width: 0; elide: Text.ElideRight }
  P { id: e; n: "e"; width: 0; text: "Select File"; wrapMode: Text.Wrap }
  P { id: f; n: "f"; width: 50; text: "Select File"; elide: Text.ElideRight }
  P { id: g; n: "g"; width: 0; text: "Select File"; elide: Text.ElideRight; horizontalAlignment: Text.AlignHCenter }
  Column { width: 0; P { id: h; n: "h"; width: parent.width; text: "Select File"; elide: Text.ElideRight; onHeightChanged: console.log("h height", height) } }
  Component.onCompleted: { d.text = "Select File"; d.p("text"); a.width = 50; a.p("50"); a.width = 0; a.p("0 again"); f.width = 0; f.p("0"); f.text = "Another text here"; f.p("other"); a.elide = Text.ElideNone; a.p("none"); a.elide = Text.ElideRight; a.p("right"); g.font.pixelSize = 20; g.p("20"); h.text = "Other File"; h.p("other"); Qt.quit() } }
