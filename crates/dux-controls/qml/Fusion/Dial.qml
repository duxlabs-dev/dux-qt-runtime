import QtQuick
import QtQuick.Controls.Fusion
import QtQuick.Effects
import Dux.Controls.Fusion as Base

Base.Dial {
    id: dial
    readonly property real diameter: Math.min(availableWidth, availableHeight) * 0.8
    background: Item {
        implicitWidth: 100
        implicitHeight: 100
        Rectangle {
            id: disk
            anchors.centerIn: parent
            width: dial.diameter
            height: width
            radius: width / 2
            border.color: dial.visualFocus ? Fusion.highlightedOutline(dial.palette) : "#777777"
            gradient: Gradient {
                GradientStop { position: 0; color: "white" }
                GradientStop { position: 1; color: Qt.darker(dial.palette.button, 1.09) }
            }
            RectangularShadow {
                z: -1
                anchors.fill: parent
                offset: Qt.vector2d(1, 1)
                blur: 4
                radius: disk.radius
                color: "#44000000"
            }
            Rectangle {
                anchors.fill: parent
                anchors.margins: 1
                radius: width / 2
                color: "transparent"
                border.color: "white"
            }
        }
    }
    handle: Rectangle {
        id: dot
        width: dial.availableWidth / 7
        height: dial.availableHeight / 7
        x: dial.leftPadding + (dial.availableWidth - width) / 2
        y: dial.topPadding + (dial.availableHeight - height) / 2
        radius: width / 2
        border.color: Fusion.outline(dial.palette)
        gradient: Gradient {
            GradientStop { position: 0; color: "#cdcdcd" }
            GradientStop { position: 1; color: dial.palette.button }
        }
        transform: [
            Translate { y: dot.height / 2 - dial.diameter * 0.4375 },
            Rotation { angle: dial.angle; origin.x: dot.width / 2; origin.y: dot.height / 2 }
        ]
    }
}
