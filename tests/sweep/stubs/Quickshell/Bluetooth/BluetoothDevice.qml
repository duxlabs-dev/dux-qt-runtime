// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property string address
    property string name
    property string deviceName
    property string icon
    property int state
    property bool connected
    property bool paired
    property bool bonded
    property bool pairing
    property bool trusted
    property bool blocked
    property bool wakeAllowed
    property bool batteryAvailable
    property real battery
    property var adapter: null
    property string dbusPath
    function connect() {}
    function disconnect() {}
    function pair() {}
    function cancelPair() {}
    function forget() {}
}
