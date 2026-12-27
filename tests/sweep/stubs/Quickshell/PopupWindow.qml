// Written by make_stubs.py.
import QtQuick

QtObject {
    id: root
    property var parentWindow: null
    property int relativeX
    property int relativeY
    property PopupAnchor anchor: PopupAnchor {}
    property bool grabFocus
    property var contentItem: null
    property bool visible
    property int implicitWidth
    property int implicitHeight
    property int width
    property int height
    property real devicePixelRatio
    property var screen: null
    property color color
    property var mask: null
    property var windowTransform: null
    property bool backingWindowVisible
    property SurfaceFormat surfaceFormat: SurfaceFormat {}
    property bool updatesEnabled
    property bool inputOnly
    property string reloadableId
    function reposition() {}
    signal closed()
    signal resourcesLost()
    signal windowConnected()
    signal windowDestroyed()
    signal backerVisibilityChanged()
    signal xChanged()
    signal yChanged()
    signal polished()
    function itemPosition(item) { return null }
    function itemRect(item) { return null }
    function mapFromItem(item, point) { return null }
    default property list<QtObject> data
}
