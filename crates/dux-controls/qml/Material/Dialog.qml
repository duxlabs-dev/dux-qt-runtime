import QtQuick
import QtQuick.Controls.Material
import Dux.Controls.Material as Base
import QtQuick.Controls.impl

Base.Dialog {
    id: dialog
    header: Label {
        visible: dialog.title.length > 0
        text: dialog.title
        elide: Text.ElideRight
        padding: 24
        bottomPadding: 0
        font.pixelSize: 24
        background: PaddedRectangle {
            radius: 28
            color: dialog.Material.dialogColor
            bottomPadding: -radius
        }
    }
    footer: DialogButtonBox {
        visible: count > 0
    }
}
