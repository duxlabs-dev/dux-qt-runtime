import QtQuick
import QtQuick.Templates as T
import Dux.Controls.Parts

T.SearchField {
    id: search
    leftPadding: mirrored && !text.length ? 0 : 28
    rightPadding: !mirrored && !text.length ? 0 : 28
    implicitWidth: Math.max(implicitBackgroundWidth, implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight, implicitContentHeight + topPadding + bottomPadding)
    contentItem: SearchInput {
        field: search
        padding: 6
        rightPadding: search.rightPadding > 0 ? 6 : 3
        font: search.font
        color: search.palette.text
        placeholderTextColor: search.palette.placeholderText
        selectionColor: search.palette.highlight
        selectedTextColor: search.palette.highlightedText
    }
    searchIndicator: SearchIcon { field: search; width: 28; margin: 3; ink: search.palette.buttonText }
    clearIndicator: SearchIcon {
        field: search
        width: 28
        margin: 3
        clear: true
        visible: search.text.length > 0
        ink: search.palette.buttonText
    }
    background: Rectangle {
        implicitWidth: 200
        implicitHeight: 40
        color: search.palette.button
        border.color: search.contentItem.activeFocus ? search.palette.highlight : search.palette.mid
        border.width: search.contentItem.activeFocus ? 2 : 1
    }
}
