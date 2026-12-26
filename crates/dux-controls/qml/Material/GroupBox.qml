import QtQuick
import QtQuick.Controls.Material
import Dux.Controls.Material as Base

Base.GroupBox {
    id: box
    label: Text {
        x: box.leftPadding
        width: box.availableWidth
        text: box.title
        font: box.font
        color: box.Material.foreground
        elide: Text.ElideRight
    }
    background: Rectangle {
        color: "transparent"
        border.color: box.Material.frameColor
        radius: 4
    }
}
