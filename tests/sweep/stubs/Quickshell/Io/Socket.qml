// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property bool connected
    property string path
    property var parser: null
    signal error(var error)
    signal connectionStateChanged()
    function write(data) {}
    function flush() {}
    signal readerChanged()
}
