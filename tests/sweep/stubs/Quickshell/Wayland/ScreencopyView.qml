// Written by make_stubs.py.
import QtQuick
import "../"

Item {
    id: root
    property var captureSource: null
    property bool paintCursor
    property bool live
    property bool hasContent
    property size sourceSize
    property size constraintSize
    signal stopped()
    signal paintCursorsChanged()
    function captureFrame() {}
}
