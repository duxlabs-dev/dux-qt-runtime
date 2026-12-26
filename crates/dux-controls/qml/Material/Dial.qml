import QtQuick
import QtQuick.Controls.Material
import Dux.Controls.Material as Base

Base.Dial {
    id: dial
    readonly property real diameter: Math.min(availableWidth, availableHeight)
    background: Item {
        implicitWidth: 100
        implicitHeight: 100
        Rectangle {
            anchors.centerIn: parent
            width: dial.diameter
            height: width
            radius: width / 2
            color: "transparent"
            border.color: dial.enabled ? dial.Material.accent : dial.Material.sliderDisabledColor
        }
    }
    handle: Rectangle {
        id: dot
        implicitWidth: 10
        implicitHeight: 10
        x: dial.leftPadding + (dial.availableWidth - width) / 2
        y: dial.topPadding + (dial.availableHeight - height) / 2
        radius: width / 2
        color: dial.enabled ? dial.Material.accent : dial.Material.sliderDisabledColor
        transform: [
            Translate { y: dot.height / 2 - dial.diameter * 0.4 },
            Rotation { angle: dial.angle; origin.x: dot.width / 2; origin.y: dot.height / 2 }
        ]
        Rectangle {
            anchors.centerIn: parent
            width: 34
            height: width
            radius: width / 2
            visible: dial.hovered || dial.pressed || dial.visualFocus
            color: dial.Material.accent
            opacity: 0.12
        }
    }
}
