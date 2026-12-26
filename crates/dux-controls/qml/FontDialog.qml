import QtQuick
import QtQuick.Controls.Basic as B
import QtQuick.Controls.impl

DialogPanel {
    id: root
    enum FontDialogOption { NoButtons = 1, DontUseNativeDialog = 2, ScalableFonts = 4, NonScalableFonts = 8, MonospacedFonts = 16, ProportionalFonts = 32 }
    property font selectedFont
    property alias currentFont: root.selectedFont
    property int options
    panelButtons: (options & 1) ? 0 : B.DialogButtonBox.Ok | B.DialogButtonBox.Cancel
    panelBody: Column {
        spacing: 8
        B.ComboBox {
            width: root.availableWidth
            model: Qt.fontFamilies()
            displayText: root.selectedFont.family
            onActivated: index => root.selectedFont.family = textAt(index)
        }
        Row {
            spacing: 6
            B.SpinBox {
                from: 1; to: 512
                value: Math.max(1,root.selectedFont.pointSize)
                onValueModified: root.selectedFont.pointSize = value
            }
            B.CheckBox {
                text: "Bold"; checked: root.selectedFont.bold
                onClicked: root.selectedFont.bold = checked
            }
            B.CheckBox {
                text: "Italic"; checked: root.selectedFont.italic
                onClicked: root.selectedFont.italic = checked
            }
        }
        Text {
            text: "Aa Bb Cc 0123"
            color: root.palette.windowText
            font: root.selectedFont
            width: root.availableWidth
            clip: true
        }
    }
}
