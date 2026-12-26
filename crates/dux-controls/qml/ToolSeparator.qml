import QtQuick
import QtQuick.Templates as T
T.Control {
    property int orientation: Qt.Vertical
    readonly property bool vertical: orientation === Qt.Vertical
    readonly property bool horizontal: orientation === Qt.Horizontal
}
