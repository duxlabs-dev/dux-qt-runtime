import QtQuick
import QtQuick.Templates as T

// Enough around what is tried to be an app: 96 buttons, each with a background and a label.
Window {
    id: window
    visible: true
    width: 960
    height: 640
    color: "#141218"
    default property alias content: rest.data
    Grid {
        columns: 8
        Repeater {
            model: 96
            T.Button {
                id: button
                required property int index
                width: 120
                height: 40
                hoverEnabled: true
                background: Rectangle {
                    radius: 8
                    color: button.pressed ? "#4a4458" : button.hovered ? "#36343b" : "#211f26"
                }
                contentItem: Text {
                    text: "Button " + button.index
                    color: "#e6e0e9"
                    font.pixelSize: 13
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }
            }
        }
    }
    Item {
        id: rest
        anchors.fill: parent
    }
}
