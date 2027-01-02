import QtQuick
import Quickshell.Sandbox

SandboxWindow {
    id: button

    property int clicks: 0

    name: "button"
    implicitWidth: label.implicitWidth + 32
    implicitHeight: label.implicitHeight + 20

    Rectangle {
        anchors.fill: parent
        radius: 8
        color: SandboxHost.context.color
    }

    Text {
        id: label

        anchors.centerIn: parent
        text: "Clicked " + button.clicks + " times"
        font.pixelSize: 18
        color: "white"
    }

    MouseArea {
        anchors.fill: parent
        onClicked: {
            button.clicks++;
            SandboxHost.call("title", { text: label.text }, (result, error) => {
                if (error)
                    console.warn("The shell said no:", error);
            });
        }
    }
}
