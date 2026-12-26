import QtQuick
import QtQuick.Controls.Fusion
import Dux.Controls.Fusion as Base
import Dux.Controls.Parts

Base.Button {
    id: button
    icon.width: 16
    icon.height: 16
    background: Rectangle {
        id: face
        implicitWidth: 80
        implicitHeight: 24
        visible: !button.flat || button.down || button.checked || button.hovered || button.visualFocus
        radius: 2
        readonly property bool sunken: button.down || button.checked
        readonly property color base: Fusion.buttonColor(button.palette, button.highlighted, sunken, button.hovered)
        border.width: 1
        border.color: button.highlighted || button.visualFocus ? Fusion.highlightedOutline(button.palette)
                      : button.enabled ? Fusion.outline(button.palette) : "#c4c4c4"
        gradient: Gradient {
            GradientStop { position: 0; color: face.sunken ? face.base : Fusion.gradientStart(face.base) }
            GradientStop { position: 1; color: face.sunken ? face.base : Fusion.gradientStop(face.base) }
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: 1
            color: "transparent"
            radius: 1
            border.color: Fusion.innerContrastLine
        }
    }
    contentItem: ButtonLabel {
        control: button
        ink: button.enabled ? button.palette.buttonText : button.palette.disabled.buttonText
    }
}
