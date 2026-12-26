import QtQuick
import QtQuick.Controls.Fusion as F
import QtQuick.Controls.Material

Item {
    F.TextField { id: a; placeholderText: "Title" }
    F.TextArea { id: b; text: "Agenda" }
    TextField { id: c; font.pixelSize: 16; placeholderText: "Title" }
    TextArea { id: d; font.pixelSize: 16; text: "Agenda" }
    Component.onCompleted: {
        for (let field of [a, b, c, d]) {
            console.log(field.implicitBackgroundWidth, field.implicitBackgroundHeight, field.implicitWidth, field.implicitHeight)
            console.log(field.padding, field.leftPadding, field.rightPadding, field.topPadding, field.bottomPadding, field.verticalAlignment)
        }
        console.log(c.Material.containerStyle, d.Material.containerStyle, c.color, c.selectionColor, d.placeholderTextColor)
        c.Material.containerStyle = Material.Filled
        console.log(c.topPadding, c.bottomPadding, c.implicitHeight)
        c.text = "Meeting"
        console.log(c.topPadding, c.bottomPadding, c.implicitHeight)
        Qt.quit()
    }
}
