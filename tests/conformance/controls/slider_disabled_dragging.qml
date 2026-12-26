import QtQuick
import "sliders"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 100 20", "wait 20", "move 120 20", "wait 20", "move 150 20", "wait 20", "release 150 20", "wait 20"]
    LoggedSlider {
        onValueChanged: console.log("value", value.toFixed(3))
        onVisualPositionChanged: if (value > 0.55)
            enabled = false
    }
}
