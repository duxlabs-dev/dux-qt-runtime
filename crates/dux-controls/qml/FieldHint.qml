import QtQuick

Text {
    required property Item field
    x: field.leftPadding
    y: field.topPadding
    width: field.width - field.leftPadding - field.rightPadding
    height: field.height - field.topPadding - field.bottomPadding
    verticalAlignment: field.verticalAlignment
    horizontalAlignment: field.horizontalAlignment
    font: field.font
    text: field.placeholderText
    color: field.placeholderTextColor
    visible: !field.text.length && !field.preeditText.length
    elide: Text.ElideRight
}
