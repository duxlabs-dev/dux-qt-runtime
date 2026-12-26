import QtQuick

Item {
    width: 520
    height: 200
    Repeater {
        model: 2
        Rectangle {
            required property int index
            x: 30 + index * 260
            y: 30
            width: 200
            height: 140
            color: "#243454"
            scale: 0.9
            opacity: 0.85
            transform: Rotation {
                origin.x: 100
                origin.y: 70
                axis { x: 0; y: 1; z: 0 }
                angle: index ? -32 : 32
                distanceToPlane: index ? 250 : 1024
            }
            Rectangle {
                x: 10
                y: 10
                width: 60
                height: 120
                color: "#c5863a"
            }
        }
    }
}
