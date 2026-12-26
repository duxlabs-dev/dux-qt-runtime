import QtQuick
Window { width: 300; height: 200; visible: true; id: w
 Text { id: k; width: -4; elide: Text.ElideRight; font.family: "Google Sans Flex"; font.pixelSize: 18; fontSizeMode: Text.HorizontalFit }
 Text { id: l; width: -4; elide: Text.ElideRight; font.family: "Google Sans Flex"; font.pixelSize: 18; fontSizeMode: Text.HorizontalFit; visible: false }
 Text { id: m; width: -4; elide: Text.ElideRight; font.family: "Google Sans Flex"; font.pixelSize: 18; fontSizeMode: Text.VerticalFit }
 function p(q) { console.log(q, [k, l, m].map(t => [t.height, t.implicitHeight].join(",")).join(" | ")) }
 Component.onCompleted: p("done")
 Timer { interval: 100; running: true; onTriggered: { p("then"); Qt.quit() } }
}
