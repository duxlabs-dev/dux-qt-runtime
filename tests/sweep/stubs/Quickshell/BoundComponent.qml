// Written by make_stubs.py.
import QtQuick

Item {
    id: root
    property var item: null
    property Component sourceComponent
    property string source
    property bool bindValues
    property real implicitWidth
    property real implicitHeight
    signal loaded()
    function updateSize() {}
    function updateImplicitSize() {}
}
