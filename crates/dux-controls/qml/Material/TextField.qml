import QtQuick
import QtQuick.Controls.Material
import QtQuick.Templates as T
import Dux.Controls.Parts

T.TextField {
    id: control
    Material.containerStyle: Material.Outlined
    leftPadding: Material.textFieldHorizontalPadding
    rightPadding: Material.textFieldHorizontalPadding
    bottomPadding: Material.textFieldVerticalPadding
    topInset: clip ? Math.ceil(metrics.height) / 2 : 0
    topPadding: bottomPadding + (hint.filled
                ? (hint.floating && placeholderText.length ? Math.ceil(metrics.height) : 0)
                : topInset)
    verticalAlignment: TextInput.AlignVCenter
    implicitWidth: (implicitBackgroundWidth + leftInset + rightInset)
                   || (Math.max(contentWidth, prompt.advanceWidth) + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight + topInset + bottomInset, contentHeight + topPadding + bottomPadding)
    TextMetrics { id: prompt; font: control.font; text: control.placeholderText }
    cursorDelegate: MaterialCursor {}
    color: enabled ? Material.foreground : Material.hintTextColor
    placeholderTextColor: enabled && activeFocus ? Material.accent : Material.hintTextColor
    selectionColor: Material.accent
    selectedTextColor: Material.primaryHighlightedTextColor
    FontMetrics { id: metrics; font: control.font }
    MaterialFieldHint { id: hint; field: control; room: control.height }
    background: MaterialFieldFrame { field: control; gap: hint.gap }
}
