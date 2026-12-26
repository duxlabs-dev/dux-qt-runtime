import QtQuick
import QtQuick.Controls

// A size in points is drawn in whole pixels, whatever the font says it is.
Item {
    id: root
    component P: Text {
        id: p
        required property real modelData
        text: "Go to Settings"; font.family: "Google Sans Flex"; font.pointSize: modelData
        FontMetrics { id: m; font: p.font }
        FontInfo { id: i; font: p.font }
        function tell(): void {
            console.log(modelData, implicitWidth, implicitHeight, font.pixelSize, font.pointSize, fontInfo.pixelSize, fontInfo.pointSize,
                i.pixelSize, i.pointSize, m.height, m.advanceWidth("Go"))
        }
    }
    Repeater { id: r; model: [6, 8, 8.5, 10, 10.1, 10.5, 11, 13, 14, 16.875, 22]; P {} }
    TextInput { id: input; font.family: "Google Sans Flex"; font.pointSize: 14; text: "Settings" }
    TextEdit { id: edit; font.family: "Google Sans Flex"; font.pointSize: 14; text: "Settings" }
    Label { id: label; font.family: "Google Sans Flex"; font.pointSize: 14; text: "Settings" }
    Text { id: rich; font.family: "Google Sans Flex"; textFormat: Text.RichText; text: "<span style='font-size:14pt'>Settings</span>" }
    Text { id: linked; font.family: "Google Sans Flex"; font.pointSize: label.font.pointSize; text: "Settings" }
    Text { id: px; font.family: "Google Sans Flex"; font.pixelSize: label.font.pixelSize; text: "Settings" }
    Component.onCompleted: {
        for (let n = 0; n < r.count; n++) r.itemAt(n).tell()
        console.log(input.contentWidth, edit.contentWidth, label.contentWidth, rich.contentWidth, linked.contentWidth, px.contentWidth)
        Qt.quit()
    }
}
