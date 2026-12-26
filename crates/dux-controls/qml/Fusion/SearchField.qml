import QtQuick
import QtQuick.Controls.Fusion
import QtQuick.Templates as T
import Dux.Controls.Parts

T.SearchField {
    id: search
    leftPadding: mirrored && !text.length ? 0 : 22
    rightPadding: !mirrored && !text.length ? 0 : 22
    implicitWidth: Math.max(implicitBackgroundWidth, implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight, implicitContentHeight + topPadding + bottomPadding)
    contentItem: SearchInput {
        field: search
        leftPadding: 6
        rightPadding: 6
        font: search.font
        color: enabled ? search.palette.text : search.palette.disabled.text
        placeholderTextColor: search.palette.placeholderText
        selectionColor: search.palette.highlight
        selectedTextColor: search.palette.highlightedText
    }
    searchIndicator: SearchIcon { field: search; framed: true; ink: search.palette.text }
    clearIndicator: SearchIcon { field: search; framed: true; ink: search.palette.text; clear: true; visible: search.text.length > 0 }
    background: Rectangle {
        implicitWidth: 120
        implicitHeight: 24
        radius: 2
        color: search.enabled ? search.palette.base : search.palette.disabled.base
        border.color: search.contentItem.activeFocus ? Fusion.highlightedOutline(search.palette) : Fusion.outline(search.palette)
        Rectangle {
            x: 2; y: 1
            width: Math.max(0, parent.width - 4)
            height: 1
            color: Fusion.topShadow
        }
    }
}
