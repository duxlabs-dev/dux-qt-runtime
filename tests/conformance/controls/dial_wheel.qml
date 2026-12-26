import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["wheel 100 100 0 120", "wait 20", "wheel 100 100 0 -120", "wait 20", "wheel 100 100 120 0", "wait 20", "wheel 100 100 0 40", "wait 20"]
    T.Dial {
        width: 200
        height: 200
        value: 0.5
        wheelEnabled: true
        onPressedChanged: console.log("pressed is", pressed)
        onMoved: console.log("moved", value.toFixed(3), position.toFixed(3))
        onValueChanged: console.log("value", value.toFixed(3))
    }
}
