import QtQuick
import QtQuick.Controls.Material

Popup {
    id: popup
    property Item box
    property Item bar: ScrollIndicator { }
    readonly property real room: box.Window.height - topMargin - bottomMargin

    width: box.width
    font: box.font
    height: Math.min(contentItem.implicitHeight + topPadding + bottomPadding, room)
    // Its size is no wish of its own.
    implicitWidth: 0
    implicitHeight: 0
    topMargin: 12
    bottomMargin: 12
    padding: 0
    verticalPadding: 8
    contentItem: ListView {
        clip: true
        implicitHeight: contentHeight
        model: popup.box.delegateModel
        currentIndex: popup.box.highlightedIndex
        highlightMoveDuration: 0
        ScrollIndicator.vertical: popup.bar
    }
}
