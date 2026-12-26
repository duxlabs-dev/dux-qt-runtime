import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    Button {
        id: button; width: 70; height: 30
        checkable: true; autoExclusive: true
        onPressed: console.log("pressed", down, checked)
        onReleased: console.log("released", down, checked)
        onClicked: console.log("clicked", checked)
        onToggled: console.log("toggled", checked)
        onCheckedChanged: console.log("checked", checked)
        onDownChanged: console.log("down", down)
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            button.click()
            button.click()
            console.log("final", button.checked, button.pressed, button.down)
            Qt.quit()
        }
    }
}
