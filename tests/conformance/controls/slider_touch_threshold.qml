import QtQuick
import "sliders"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["touch press 1 100 20", "wait 20", "touch move 1 106 20", "wait 20", "touch move 1 122 20", "wait 20", "touch move 1 135 20", "wait 20", "touch release 1 135 20", "wait 20"]
    LoggedSlider {
        onValueChanged: console.log("value", value.toFixed(3))
        touchDragThreshold: 20
    }
}
