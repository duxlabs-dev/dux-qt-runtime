import QtQuick
import Dux.Controls.Fields
LabelBase {
    id: label
    property Item background
    property Item _placedBackground
    property real leftInset: 0
    property real rightInset: 0
    property real topInset: 0
    property real bottomInset: 0
    readonly property real implicitBackgroundWidth: background?.implicitWidth ?? 0
    readonly property real implicitBackgroundHeight: background?.implicitHeight ?? 0
    onBackgroundChanged: {
        // The style's own can be there first.
        if (_placedBackground) {
            _placedBackground.visible = false
            _placedBackground.parent = null
        }
        _placedBackground = background
        if (!background) return
        background.parent = label
        background.z = -1
        background.x = Qt.binding(() => label.leftInset)
        background.y = Qt.binding(() => label.topInset)
        background.width = Qt.binding(() => label.width - label.leftInset - label.rightInset)
        background.height = Qt.binding(() => label.height - label.topInset - label.bottomInset)
    }
}
