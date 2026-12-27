// Written by make_stubs.py.
import QtQuick

QtObject {
    id: root
    property bool isSeparator
    property bool enabled
    property string text
    property string icon
    property int buttonType
    property int checkState
    property bool hasChildren
    signal triggered()
    signal opened()
    signal closed()
    function display(parentWindow, relativeX, relativeY) {}
    signal menuChanged()
}
