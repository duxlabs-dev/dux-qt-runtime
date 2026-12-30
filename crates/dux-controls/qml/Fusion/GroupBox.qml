import QtQuick
import Dux.Controls.Fusion as Base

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
        color: box.palette.windowText
        elide: Text.ElideRight
    }
    background: Rectangle {
        color: "#03000000"
        border.color: "#b7b7b7"
        radius: 2
    }
}
