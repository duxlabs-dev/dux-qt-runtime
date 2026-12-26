import QtQuick
import QtQuick.Controls.Material

Text {
    required property Item field
    /// What it stands in the middle of while it is no label.
    property real room: field.Material.textFieldHeight
    readonly property bool floating: field.activeFocus || field.text.length > 0 || field.preeditText.length > 0
    readonly property bool filled: field.Material.containerStyle === Material.Filled
    readonly property real gap: floating && text.length > 0 ? Math.min(width, implicitWidth) * scale + 8 : 0
    x: field.leftPadding
    y: floating ? (filled ? field.Material.textFieldVerticalPadding : field.topInset - height / 2) : (room - height) / 2
    width: Math.max(0, field.width - field.leftPadding - field.rightPadding)
    text: field.placeholderText
    color: field.placeholderTextColor
    font: field.font
    horizontalAlignment: field.horizontalAlignment
    scale: floating ? 0.8 : 1
    transformOrigin: horizontalAlignment === Text.AlignHCenter ? Item.Center
                     : horizontalAlignment === Text.AlignRight ? Item.Right : Item.Left
    elide: Text.ElideRight
}
