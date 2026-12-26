import QtQuick
import QtQuick.Effects
import QtQuick.Controls.Material
import Dux.Controls.Material as Base
import Dux.Controls.Parts

Base.Button {
    id: button
    icon.width: 18
    icon.height: 18
    background: Rectangle {
        id: face
        implicitWidth: 64
        implicitHeight: 40
        radius: Math.min(width / 2, height / 2, button.Material.roundedScale)
        color: button.Material.buttonColor(button.Material.theme, button.Material.background,
                                           button.Material.accent, button.enabled, button.flat,
                                           button.highlighted, button.checked)
        RectangularShadow {
            anchors.fill: parent
            z: -1
            visible: !button.flat && button.enabled && button.Material.elevation > 0
            radius: face.radius
            offset: Qt.vector2d(0, button.Material.elevation / 2)
            blur: (button.down ? 8 : button.Material.elevation) * 2
            color: "#44000000"
        }
        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: button.down ? button.Material.rippleColor
                 : button.checked || button.hovered || button.visualFocus ? "#16ffffff" : "transparent"
        }
    }
    contentItem: ButtonLabel {
        control: button
        ink: !button.enabled ? button.Material.hintTextColor
             : button.highlighted && !button.flat ? "white"
             : button.checked || button.highlighted ? button.Material.accent : button.Material.foreground
    }
}
