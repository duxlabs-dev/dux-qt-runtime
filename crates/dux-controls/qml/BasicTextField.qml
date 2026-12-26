import QtQuick
import QtQuick.Templates as T
import Dux.Controls.Parts

T.TextField {
    id: control
    padding: 6
    leftPadding: padding + 4
    color: palette.text
    selectionColor: palette.highlight
    selectedTextColor: palette.highlightedText
    placeholderTextColor: palette.placeholderText
    verticalAlignment: TextInput.AlignVCenter
    implicitWidth: (implicitBackgroundWidth + leftInset + rightInset)
                   || (Math.max(contentWidth, hint.implicitWidth) + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight + topInset + bottomInset, contentHeight + topPadding + bottomPadding)
    background: Rectangle {
        implicitWidth: 200
        implicitHeight: 40
        color: control.palette.base
        border.color: control.activeFocus ? "#0066ff" : "#b0b0b0"
        border.width: control.activeFocus ? 2 : 1
    }
    FieldHint { id: hint; field: control }
}
