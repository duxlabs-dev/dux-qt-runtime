import QtQuick
import QtQuick.Controls

Item {
    id: root
    property int side: 80
    Popup {
        width: root.side + 10
        padding: 5
        contentItem: Column {
            Item {
                id: grid
                width: parent.width
                height: 20
                Repeater {
                    model: 1
                    delegate: Rectangle {
                        width: grid.width
                        height: 20
                        radius: width / 2
                        Behavior on radius {
                            id: b
                            NumberAnimation {
                                duration: 1000
                                Component.onCompleted: console.log("made")
                            }
                        }
                        Component.onCompleted: console.log("cell", width, radius, b.targetValue)
                    }
                }
            }
        }
    }
    Component.onCompleted: {
        console.log("root", grid.width)
        side = 90
        console.log("resize", grid.width)
        Qt.quit()
    }
}
