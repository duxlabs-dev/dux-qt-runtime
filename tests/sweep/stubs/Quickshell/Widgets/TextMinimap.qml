// Written by make_stubs.py.
import QtQuick
import "../"

Item {
    id: root
    property var document: null
    property color color
    property real lineHeight
    property real charWidth
    property int tabWidth
    property real contentY
    property real contentHeight
    property real viewportHeight
    property real documentY
    property real sliderY
    property real sliderHeight
    signal sliderChanged()
    function contentYAt(y) { return 0 }
    function contentYForSlider(sliderY) { return 0 }
    function lineAt(y) { return 0 }
}
