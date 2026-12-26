// macOS: cocoa
import QtQuick
import QtQuick.Window
Window {
    visible: true; width: 300; height: 200
    TextInput { id: a; font.pixelSize: 12; text: "abc"; topPadding: 3; leftPadding: 5 }
    TextInput { id: b; font.pixelSize: 12; text: "abc"; topPadding: 3; leftPadding: 5; width: 60; height: 40; horizontalAlignment: TextInput.AlignRight; verticalAlignment: TextInput.AlignBottom }
    TextEdit { id: c; font.pixelSize: 12; text: "abc"; topPadding: 3; leftPadding: 5 }
    TextEdit { id: d; font.pixelSize: 12; text: "abc"; topPadding: 3; leftPadding: 5; width: 60; height: 40; horizontalAlignment: TextInput.AlignRight; verticalAlignment: TextInput.AlignBottom }
    Timer { interval: 100; running: true; onTriggered: { [a, b, c, d].forEach((o, n) => { const r = o.positionToRectangle(0), q = o.cursorRectangle; console.log("N=" + n, r.x.toFixed(1), r.y, r.width, r.height, q.x.toFixed(1), q.y, o.positionAt(12, 10)) }); Qt.quit() } }
}
