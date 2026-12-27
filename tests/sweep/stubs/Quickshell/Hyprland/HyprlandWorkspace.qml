// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property string address
    property int id
    property int type
    property string name
    property bool active
    property bool focused
    property bool urgent
    property bool hasFullscreen
    property var lastIpcObject
    property var monitor: null
    property var toplevels: ({ values: [] })
    function updateUrgent() {}
    function activate() {}
}
