// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property string name
    property bool enabled
    property int state
    property bool discoverable
    property int discoverableTimeout
    property bool discovering
    property bool pairable
    property int pairableTimeout
    property var devices: ({ values: [] })
    property string adapterId
    property string dbusPath
}
