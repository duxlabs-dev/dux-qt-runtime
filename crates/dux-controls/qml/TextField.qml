import QtQuick
import Dux.Controls.Fields
FieldBase {
    id: field
    property string placeholderText
    property color placeholderTextColor: "black"
    property real leftInset: 0
    property real rightInset: 0
    property real topInset: 0
    property real bottomInset: 0
    property Item background
    property Item _placedBackground
    readonly property real implicitBackgroundWidth: background?.implicitWidth ?? 0
    readonly property real implicitBackgroundHeight: background?.implicitHeight ?? 0
    selectByMouse: true
    activeFocusOnTab: true
    onBackgroundChanged: {
        // The style's own can be there first.
        if (_placedBackground) {
            _placedBackground.visible = false
            _placedBackground.parent = null
        }
        _placedBackground = background
        if (!background) return
        background.parent = field
        background.z = -1
        background.x = Qt.binding(() => field.leftInset)
        background.y = Qt.binding(() => field.topInset)
        background.width = Qt.binding(() => field.width - field.leftInset - field.rightInset)
        background.height = Qt.binding(() => field.height - field.topInset - field.bottomInset)
    }
}
