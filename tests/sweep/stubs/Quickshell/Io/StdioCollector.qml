// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property string text
    property var data
    property bool waitForEnd
    signal streamFinished()
    signal read(var data)
}
