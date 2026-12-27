// Written by make_stubs.py.
import QtQuick

QtObject {
    id: root
    property string name
    property string model
    property string serialNumber
    property int x
    property int y
    property int width
    property int height
    property real physicalPixelDensity
    property real logicalPixelDensity
    property real devicePixelRatio
    property int orientation
    property int primaryOrientation
    signal geometryChanged()
    function screenDestroyed() {}
    function toString() { return "" }
}
