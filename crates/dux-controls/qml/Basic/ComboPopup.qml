import QtQuick
import QtQuick.Controls.Basic

Popup {
    id: popup
    property Item box
    property Item bar: ScrollIndicator { }
    readonly property real room: box.Window.height - topMargin - bottomMargin

    y: box.height
    width: box.width
    font: box.font
    height: Math.min(contentItem.implicitHeight + topPadding + bottomPadding, room)
    // Its size is no wish of its own.
    implicitWidth: 0
    implicitHeight: 0
    topMargin: 6
    bottomMargin: 6
    padding: 0
    contentItem: ListView {
        clip: true
        implicitHeight: contentHeight
        model: popup.box.delegateModel
        currentIndex: popup.box.highlightedIndex
        highlightMoveDuration: 0
        ScrollIndicator.vertical: popup.bar
    }
}
