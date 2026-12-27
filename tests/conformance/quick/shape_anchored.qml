import QtQuick
import QtQuick.Shapes

// A shape hears of its paths once it followed its anchors, so lines placed by its size aren't in a loop.
Window {
    visible: true
    width: 300
    height: 200

    function log(what, value) {
        console.log(what, value.toFixed(2));
        return value;
    }

    component Chip: Item {
        id: chip

        property real radius: 8

        width: 90
        height: 20

        Shape {
            id: shape

            anchors.fill: parent
            onWidthChanged: log("width", width)
            onImplicitWidthChanged: log("implicit", implicitWidth)
            onBoundingRectChanged: log("bounds", boundingRect.width)
            Component.onCompleted: console.log("done")

            ShapePath {
                strokeWidth: 2
                capStyle: ShapePath.FlatCap
                startX: log(" start", 1 + chip.radius)
                onChanged: console.log("path")

                PathLine {
                    x: log(" line", shape.width - 1 - chip.radius)
                    y: 1
                }
                PathLine {
                    x: log(" corner", shape.width - 1)
                    y: 1
                }
            }
        }
    }

    Chip {}

    Loader {
        id: loader
    }

    Component {
        id: later

        Chip {}
    }

    Timer {
        interval: 20
        running: true
        onTriggered: {
            console.log("-- later");
            loader.sourceComponent = later;
            console.log("-- radius");
            loader.item.radius = 4;
            Qt.quit();
        }
    }
}
