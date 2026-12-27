// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property real margin
    property real extraMargin
    property real topMargin
    property real bottomMargin
    property real leftMargin
    property real rightMargin
    property bool resizeChild
    property real implicitWidth
    property real implicitHeight
    property var child: null
    property var wrapper: null
    function setWrapperImplicitWidth() {}
    function setWrapperImplicitHeight() {}
    signal initializedChildChanged()
}
