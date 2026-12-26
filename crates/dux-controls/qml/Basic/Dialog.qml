import QtQuick
import QtQuick.Controls.Basic
import Dux.Controls.Basic as Base

Base.Dialog {
    id: dialog
    header: Label {
        visible: dialog.title.length > 0
        text: dialog.title
        elide: Text.ElideRight
        font.bold: true
        padding: 12
        leftInset: 1; topInset: 1; rightInset: 1
        background: Rectangle { color: dialog.palette.base }
    }
    footer: DialogButtonBox {
        visible: count > 0
    }
}
