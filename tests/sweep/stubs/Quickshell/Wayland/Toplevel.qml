// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property string appId
    property string title
    property var parent: null
    property bool activated
    property var screens: []
    property bool maximized
    property bool minimized
    property bool fullscreen
    signal closed()
    function activate() {}
    function close() {}
    function fullscreenOn(screen) {}
    function setRectangle(window, rect) {}
    function unsetRectangle() {}
}
