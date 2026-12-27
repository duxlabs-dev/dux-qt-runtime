// Written by make_stubs.py.
import QtQuick

QtObject {
    id: root
    property var window: null
    property var item: null
    property Box rect: Box {}
    property Margins margins: Margins {}
    property int edges
    property int gravity
    property int adjustment
    signal anchoring()
    signal backingWindowVisibilityChanged()
    signal windowRectChanged()
    function updateAnchor() {}
}
