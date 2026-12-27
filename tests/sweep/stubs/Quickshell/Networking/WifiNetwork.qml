// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property real signalStrength
    property int security
    property string name
    property var device: null
    property var nmSettings: []
    property bool connected
    property bool known
    property int state
    property bool stateChanging
    signal requestConnectWithPsk(var psk)
    function connectWithPsk(psk) {}
    signal connectionFailed(var reason)
    signal requestConnect()
    signal requestConnectWithSettings(var settings)
    signal requestDisconnect()
    signal requestForget()
    function connect() {}
    function connectWithSettings(settings) {}
    function disconnect() {}
    function forget() {}
}
