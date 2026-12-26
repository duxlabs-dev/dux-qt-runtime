import QtQuick
import QtQuick.Templates as T
import QtQuick.Controls.Basic as B

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["move 150 150", "wait 20", "move 20 10", "wait 20", "press 20 10", "wait 20", "move 150 150", "wait 20", "release 150 150", "wait 20"]
    T.Pane {
        hoverEnabled: true
        width: 200
        height: 200
        contentItem: Item {
            B.Button {
                width: 100
                height: 40
                onHoveredChanged: console.log('hovered', hovered)
                Component.onCompleted: console.log(hoverEnabled)
            }
        }
    }
}
