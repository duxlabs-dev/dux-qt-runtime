import QtQuick
import QtQuick.Controls

// Which of a font's tables gives the height of a line, and what counts the space that the font asks for between lines.
Item {
    id: root
    component One: Item {
        id: one
        required property string modelData
        FontLoader { id: loader; source: "line_metrics/" + one.modelData + ".ttf" }
        readonly property font of: Qt.font({ family: loader.font.family, pixelSize: 40 })
        FontMetrics { id: metrics; font: one.of }
        Text { id: plain; font: one.of; text: "AB\nA" }
        Text { id: styled; font: one.of; text: "AB<br>A"; textFormat: Text.StyledText }
        Text { id: rich; font: one.of; text: "AB<br>A"; textFormat: Text.RichText }
        Text { id: spaced; font: one.of; text: "AB\nA"; lineHeight: 1.5 }
        Text { id: none; font: one.of }
        Label { id: label; font: one.of; text: "AB\nA" }
        TextInput { id: input; font: one.of; text: "AB" }
        TextEdit { id: edit; font: one.of; text: "AB\nA" }
        TextArea { id: area; font: one.of; text: "AB\nA" }
        function tell(): void {
            console.log(modelData, metrics.ascent, metrics.descent, metrics.leading, metrics.lineSpacing, "|",
                plain.implicitHeight, plain.baselineOffset, styled.implicitHeight, rich.implicitHeight, spaced.implicitHeight,
                none.implicitHeight, label.implicitHeight, "|", input.contentHeight, edit.contentHeight,
                edit.positionToRectangle(3), area.contentHeight)
        }
    }
    Repeater {
        id: all
        model: ["Windows", "Typographic", "NoWindows", "NoTypographic", "OnlyTypographic"]
        One {}
    }
    Timer {
        interval: 200; running: true
        onTriggered: {
            for (let n = 0; n < all.count; n++) all.itemAt(n).tell()
            Qt.quit()
        }
    }
}
