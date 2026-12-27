// Written by make_stubs.py.
import QtQuick
import "../"

QtObject {
    id: root
    property int layer
    property string namespace
    property int keyboardFocus
    property bool focusOnMap
    property PanelAnchors anchors: PanelAnchors {}
    property int exclusiveZone
    property int exclusionMode
    property Margins margins: Margins {}
    property bool aboveWindows
    property bool focusable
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
    function updateAutoExclusion() {}
    function releaseKeyboardFocus() {}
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
