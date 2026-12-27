// Written by make_stubs.py.
pragma Singleton
import QtQuick
import "../"

QtObject {
    id: root
    property var devices: ({ values: [] })
    property int backend
    property bool wifiEnabled
    property bool wifiHardwareEnabled
    property bool canCheckConnectivity
    property bool connectivityCheckEnabled
    property int connectivity
    function checkConnectivity() {}
}
