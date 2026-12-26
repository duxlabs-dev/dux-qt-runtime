import QtQuick
import QtQuick.Controls.Fusion
import Dux.Controls.Fusion as Base

Base.Dialog {
    id: dialog
    header: Label {
        visible: dialog.title.length > 0
        text: dialog.title
        elide: Text.ElideRight
        font.bold: true
        padding: 6
    }
    footer: DialogButtonBox {
        visible: count > 0
    }
}
