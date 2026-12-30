import QtQuick
import QtQuick.Controls.Material
import Dux.Controls.Material as Base

Base.GroupBox {
    id: box
    implicitLabelWidth: label ? label.implicitWidth : 0
    implicitLabelHeight: label ? label.implicitHeight : 0
    implicitWidth: Math.max(implicitBackgroundWidth + leftInset + rightInset,
                            Math.max(contentWidth, implicitLabelWidth) + leftPadding + rightPadding)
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
