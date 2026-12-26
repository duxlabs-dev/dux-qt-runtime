import QtQuick
import QtQuick.Controls.Material
import QtQuick.Templates as T
import Dux.Controls.Parts

T.SearchField {
    id: search
    Material.containerStyle: Material.Outlined
    leftPadding: mirrored && !text.length ? 0 : 28
    rightPadding: !mirrored && !text.length ? 0 : 28
    implicitWidth: Math.max(implicitBackgroundWidth, implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight, implicitContentHeight + topPadding + bottomPadding)
    contentItem: SearchInput {
        field: search
        leftPadding: 22
        rightPadding: 22
        topPadding: 8
        bottomPadding: 8
        color: enabled ? Material.foreground : Material.hintTextColor
        placeholderTextColor: enabled && search.activeFocus ? Material.accent : Material.hintTextColor
        selectionColor: Material.accent
        selectedTextColor: Material.primaryHighlightedTextColor
    }
    searchIndicator: SearchIcon { field: search; ink: enabled ? Material.foreground : Material.hintTextColor }
    clearIndicator: SearchIcon {
        field: search
        clear: true
        visible: search.text.length > 0
        ink: enabled ? Material.foreground : Material.hintTextColor
    }
    background: MaterialFieldFrame { field: search; implicitWidth: 160; gap: 0 }
}
