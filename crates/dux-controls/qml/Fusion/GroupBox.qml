import QtQuick
import Dux.Controls.Fusion as Base

Base.GroupBox {
    id: box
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
