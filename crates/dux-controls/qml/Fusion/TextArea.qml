import QtQuick
import QtQuick.Templates as T
import Dux.Controls.Parts

T.TextArea {
    id: control
    padding: 6
    leftPadding: padding + 4
    implicitWidth: Math.max(implicitBackgroundWidth + leftInset + rightInset,
                            Math.max(contentWidth, hint.implicitWidth) + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight + topInset + bottomInset,
                             Math.max(contentHeight, hint.implicitHeight) + topPadding + bottomPadding)
    color: palette.text
    placeholderTextColor: palette.placeholderText
    selectionColor: palette.highlight
    selectedTextColor: palette.highlightedText
    FieldHint { id: hint; field: control }
    background: FusionFieldFrame { field: control }
}
