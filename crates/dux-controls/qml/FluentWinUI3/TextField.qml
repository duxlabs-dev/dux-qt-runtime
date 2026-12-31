import QtQuick
import QtQuick.Templates as T
import Dux.Controls.Parts

T.TextField {
    id: control
    font.pixelSize: 14
    leftPadding: 12
    rightPadding: 12
    topPadding: 5
    bottomPadding: 5
    verticalAlignment: TextInput.AlignVCenter
    implicitWidth: (implicitBackgroundWidth + leftInset + rightInset)
                   || (Math.max(contentWidth, hint.implicitWidth) + leftPadding + rightPadding)
    implicitHeight: Math.max(implicitBackgroundHeight + topInset + bottomInset, contentHeight + topPadding + bottomPadding)
    palette.text: Qt.styleHints.colorScheme === Qt.Light ? "#e4000000" : "white"
    palette.base: Qt.styleHints.colorScheme === Qt.Light ? "#b3ffffff" : "#b31e1e1e"
    color: enabled ? palette.text : Qt.alpha(palette.text, 0.365)
    selectionColor: enabled ? palette.highlight : Qt.alpha(palette.text, 0.157)
    selectedTextColor: palette.highlightedText
    placeholderTextColor: enabled ? Qt.alpha(palette.text, 0.773) : color
    FieldHint { id: hint; field: control }
    background: Rectangle {
        implicitWidth: 160
        implicitHeight: 30
        radius: 4
        color: control.activeFocus ? control.palette.base : Qt.alpha(control.palette.text, control.enabled ? 0.06 : 0.04)
        border.color: Qt.alpha(control.palette.text, 0.08)
        Rectangle {
            anchors.bottom: parent.bottom
            anchors.horizontalCenter: parent.horizontalCenter
            width: parent.width - 4
            height: control.activeFocus ? 2 : 1
            radius: 1
            color: control.activeFocus ? control.palette.highlight : Qt.alpha(control.palette.text, control.enabled ? 0.52 : 0.02)
        }
    }
}
