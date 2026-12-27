// Written by make_stubs.py.
import QtQuick

QtObject {
    id: root
    property int shape
    property int intersection
    property var item: null
    property int x
    property int y
    property int width
    property int height
    property real radius
    property real topLeftRadius
    property real topRightRadius
    property real bottomLeftRadius
    property real bottomRightRadius
    property int margin
    signal childrenChanged()
    signal changed()
    default property list<QtObject> regions
}
