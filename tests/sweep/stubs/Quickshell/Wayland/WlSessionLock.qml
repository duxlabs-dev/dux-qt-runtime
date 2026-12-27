// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property bool locked
    property bool secure
    property string reloadableId
    signal lockStateChanged()
    signal secureStateChanged()
    signal surfaceComponentChanged()
    function unlock() {}
    default property QtObject surface
}
