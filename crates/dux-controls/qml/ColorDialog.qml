import QtQuick
import QtQuick.Controls.Basic as B
import QtQuick.Controls.impl

DialogPanel {
    id: root
    enum ColorDialogOption { ShowAlphaChannel = 1, NoButtons = 2, DontUseNativeDialog = 4, NoEyeDropperButton = 8 }
    property color selectedColor: "white"
    property int options
    panelButtons: (options & 2) ? 0 : B.DialogButtonBox.Ok | B.DialogButtonBox.Cancel
    panelBody: Column {
        spacing: 8
        Rectangle { width: root.availableWidth; height: 56; color: root.selectedColor; border.color: "gray" }
        Repeater {
            model: (root.options & 1) ? 4 : 3
            delegate: Row {
                required property int index
                id: channel
                Text { width: 28; color: root.palette.windowText; text: ["R","G","B","A"][channel.index]; anchors.verticalCenter: parent.verticalCenter }
                B.Slider {
                    width: root.availableWidth - 36
                    value: [root.selectedColor.r, root.selectedColor.g, root.selectedColor.b, root.selectedColor.a][channel.index]
                    onMoved: {
                        let c = root.selectedColor
                        let rgba = [c.r, c.g, c.b, c.a]
                        rgba[channel.index] = value
                        root.selectedColor = Qt.rgba(rgba[0],rgba[1],rgba[2],rgba[3])
                    }
                }
            }
        }
    }
}
