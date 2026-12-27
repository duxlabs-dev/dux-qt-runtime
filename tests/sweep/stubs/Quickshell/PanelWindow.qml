// Written by make_stubs.py.
import QtQuick

QtObject {
    id: root
    property PanelAnchors anchors: PanelAnchors {}
    property Margins margins: Margins {}
    property int exclusiveZone
    property int exclusionMode
    property bool aboveWindows
    property bool focusable
    property bool backingWindowVisible
    property int width: implicitWidth
    property int height: implicitHeight
    property real devicePixelRatio
    property var screen: null
    property var windowTransform: null
    property color color
    property var mask: null
    property SurfaceFormat surfaceFormat: SurfaceFormat {}
    property bool updatesEnabled
    property bool inputOnly
    property string reloadableId
    signal closed()
    signal resourcesLost()
    signal windowConnected()
    function itemPosition(item) { return null }
    function itemRect(item) { return null }
    function mapFromItem(item, point) { return null }
    property real implicitWidth: 100
    property real implicitHeight: 100
    property bool visible: true
    property var contentItem: content
    property int wlr_layer
    property string wlr_namespace
    property int wlr_keyboardFocus
    property int wlr_exclusiveZone
    property int wlr_exclusionMode
    property var wlr_margins
    property bool wlr_focusOnMap
    default property alias data: content.data
    readonly property Item contentItem_: Item {
        id: content
        width: root.width
        height: root.height
    }
}
