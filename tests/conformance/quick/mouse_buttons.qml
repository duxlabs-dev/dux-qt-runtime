import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["click 10 10 right", "click 110 10 right", "press 110 10 left", "press 110 10 right", "release right", "release left", "click 110 10 middle", "press 10 10 left", "press 10 10 right", "release left", "release right"]
    MouseArea {
        width: 100; height: 100; objectName: "left"
        onPressed: m => console.log(objectName, "pressed", m.button, m.buttons)
        onReleased: m => console.log(objectName, "released", m.button, m.buttons)
        onClicked: m => console.log(objectName, "clicked", m.button)
    }
    MouseArea {
        x: 100; width: 100; height: 100; objectName: "both"; acceptedButtons: Qt.LeftButton | Qt.RightButton
        onPressed: m => console.log(objectName, "pressed", m.button, m.buttons, pressedButtons)
        onReleased: m => console.log(objectName, "released", m.button, m.buttons, pressedButtons, pressed)
        onClicked: m => console.log(objectName, "clicked", m.button)
    }
}
