import QtQuick
import QtQuick.Controls
Item {
    Control {
        id: control
        palette.button: "#123456"
        palette.buttonText: "#00ffee"
    }
    Component.onCompleted: {
        console.log(control.palette.button, control.palette.buttonText)
        control.palette.button = "red"
        console.log(control.palette.button)
        Qt.quit()
    }
}
