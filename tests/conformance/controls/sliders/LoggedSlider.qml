import QtQuick
import QtQuick.Templates as T

T.Slider {
    width: 200
    height: 40
    handle: Item {
        width: 20
        height: 20
    }
    onPressedChanged: console.log("pressed is", pressed)
    onMoved: console.log("moved", value.toFixed(3), position.toFixed(3))
}
