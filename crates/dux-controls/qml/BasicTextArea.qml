import QtQuick
import QtQuick.Templates as T
import Dux.Controls.Parts

T.TextArea {
    id: control
    padding: 6
    leftPadding: padding + 4
    color: palette.text
    selectionColor: palette.highlight
    selectedTextColor: palette.highlightedText
    placeholderTextColor: palette.placeholderText
    implicitWidth: Math.max(implicitBackgroundWidth + leftInset + rightInset, Math.max(contentWidth, placeholder.implicitWidth) + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight + topInset + bottomInset, Math.max(contentHeight, placeholder.implicitHeight) + topPadding + bottomPadding)
    background: Rectangle {
        color: control.palette.base
        border.color: control.activeFocus ? "#0066ff" : "#b0b0b0"
        border.width: control.activeFocus ? 2 : 1
    }
    FieldHint { id: placeholder; field: control }
}
