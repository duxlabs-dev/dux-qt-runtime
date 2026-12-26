import QtQuick
// macOS: cocoa

// A cut text ends in the ellipsis of its own font, else in three full stops of it, and else in nothing. When not even
// that has room, the last of several lines stays whole.
Item {
    id: root
    component One: Text {
        font.pixelSize: 40; elide: Text.ElideRight
        function tell(of: string): void { console.log(of, width, "|", contentWidth, implicitWidth, truncated, lineCount) }
    }
    component Font: Item {
        id: one
        required property string modelData
        FontLoader { id: loader; source: "line_metrics/" + one.modelData + ".ttf" }
        Repeater {
            id: all
            model: [150, 110, 60, 34, 20, 5]
            Item {
                id: at
                required property int modelData
                One { id: cut; font.family: loader.font.family; text: "ABCDEF"; width: at.modelData }
                One { id: wrapped; font.family: loader.font.family; text: "ABCDEF"; width: at.modelData; wrapMode: Text.WordWrap }
                One { id: two; font.family: loader.font.family; text: "ABC ABCDEF"; width: at.modelData; wrapMode: Text.WordWrap; maximumLineCount: 2 }
                One { id: middle; font.family: loader.font.family; text: "ABCDEF"; width: at.modelData; elide: Text.ElideMiddle }
                function tell(of: string): void { cut.tell(of + " cut"); wrapped.tell(of + " wrapped"); two.tell(of + " two"); middle.tell(of + " middle") }
            }
        }
        function tell(): void { for (let n = 0; n < all.count; n++) all.itemAt(n).tell(modelData) }
    }
    Repeater { id: fonts; model: ["Windows", "Dots"]; Font {} }
    Timer { interval: 200; running: true; onTriggered: { fonts.itemAt(0).tell(); fonts.itemAt(1).tell(); Qt.quit() } }
}
