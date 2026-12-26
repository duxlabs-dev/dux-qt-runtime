import QtQuick
import QtQuick.Templates as T
import Dux.Controls.Parts

T.TextField {
    id: control
    padding: 4
    verticalAlignment: TextInput.AlignVCenter
    implicitWidth: (implicitBackgroundWidth + leftInset + rightInset)
                   || (Math.max(contentWidth, hint.implicitWidth) + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight + topInset + bottomInset, contentHeight + topPadding + bottomPadding)
    color: palette.text
    placeholderTextColor: palette.placeholderText
    selectionColor: palette.highlight
    selectedTextColor: palette.highlightedText
    FieldHint { id: hint; field: control }
    background: FusionFieldFrame { field: control }
}
