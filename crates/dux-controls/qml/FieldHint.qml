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
    // A caret in the middle of it would be hard to see.
    visible: !field.length && !field.preeditText.length
             && !(field.activeFocus && field.horizontalAlignment === Text.AlignHCenter)
    elide: Text.ElideRight
}
