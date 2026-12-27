// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property bool scannerEnabled
    property int mode
    property int type
    property string name
    property var networks: ({ values: [] })
    property string address
    property bool connected
    property int state
    property bool nmManaged
    property bool autoconnect
    signal requestDisconnect()
    signal requestSetAutoconnect(var autoconnect)
    signal requestSetNmManaged(var managed)
    function disconnect() {}
}
