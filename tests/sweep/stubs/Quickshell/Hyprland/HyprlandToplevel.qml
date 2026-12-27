// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property string address
    property var handle: null
    property var wayland: null
    property string title
    property bool activated
    property bool urgent
    property var lastIpcObject
    property var workspace: null
    property var monitor: null
    signal waylandHandleChanged()
    signal hyprlandHandleChanged()
}
