import QtQuick
import QtQuick.Controls.Fusion

Popup {
    id: popup
    property Item box
    property Item bar: ScrollBar { }
    readonly property real room: box.Window.height - topMargin - bottomMargin

    width: box.width
    font: box.font
    height: Math.min(contentItem.implicitHeight + topPadding + bottomPadding, room)
    // Its size is no wish of its own.
    implicitWidth: 0
    implicitHeight: 0
    topMargin: 6
    bottomMargin: 6
    padding: 1
    contentItem: ListView {
        clip: true
        implicitHeight: contentHeight
        model: popup.box.delegateModel
        currentIndex: popup.box.highlightedIndex
        highlightMoveDuration: 0
        ScrollBar.vertical: popup.bar
    }
}
