import QtQuick
import QtQuick.Controls.Material
import QtQuick.Templates as T
import Dux.Controls.Parts

T.TextArea {
    id: control
    Material.containerStyle: Material.Outlined
    leftPadding: Material.textFieldHorizontalPadding
    rightPadding: Material.textFieldHorizontalPadding
    bottomPadding: Material.textFieldVerticalPadding
    topInset: (clip || (parent?.parent instanceof Flickable && parent.parent.clip)) ? Math.ceil(metrics.height) / 2 : 0
    topPadding: hint.filled && hint.floating && placeholderText.length
                ? bottomPadding + Math.ceil(metrics.height)
                : topInset + (implicitBackgroundHeight - Math.ceil(metrics.height)) / 2
    implicitWidth: Math.max(implicitBackgroundWidth + leftInset + rightInset,
                            Math.max(contentWidth, prompt.advanceWidth) + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight + topInset + bottomInset,
                             contentHeight + topPadding + bottomPadding)
    cursorDelegate: MaterialCursor {}
    color: enabled ? Material.foreground : Material.hintTextColor
    placeholderTextColor: enabled && activeFocus ? Material.accent : Material.hintTextColor
    selectionColor: Material.accent
    selectedTextColor: Material.primaryHighlightedTextColor
    FontMetrics { id: metrics; font: control.font }
    // The floating label is elided to the current width. Measure the uncut prompt independently.
    TextMetrics { id: prompt; font: control.font; text: control.placeholderText }
    MaterialFieldHint { id: hint; field: control }
    background: MaterialFieldFrame { field: control; gap: hint.gap }
}
