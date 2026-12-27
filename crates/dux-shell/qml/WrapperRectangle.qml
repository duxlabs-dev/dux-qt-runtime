// Ported from dux-qt-runtime (LGPL-3.0-only).
import QtQuick
import Quickshell.Widgets

Rectangle {
    id: root

    property bool contentInsideBorder: true
    property alias margin: manager.margin
    property real extraMargin: 0
    property alias topMargin: manager.topMargin
    property alias bottomMargin: manager.bottomMargin
    property alias leftMargin: manager.leftMargin
    property alias rightMargin: manager.rightMargin
    property alias resizeChild: manager.resizeChild
    property alias implicitWidth: manager.implicitWidth
    property alias implicitHeight: manager.implicitHeight
    property alias child: manager.child

    border.width: 0

    MarginWrapperManager {
        id: manager
        extraMargin: (root.contentInsideBorder ? root.border.width : 0) + root.extraMargin
    }
}
